#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <cuda_runtime.h>
#include <cuda_d3d11_interop.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstring>
#include <new>

#include "terrain.h"

using Microsoft::WRL::ComPtr;

namespace {
struct Detector {
    int width, height, device = 0;
    cudaLibrary_t library = nullptr;
    cudaKernel_t normalize{}, find_rows{}, best_row{};
    cudaKernel_t pose_rows{}, classify{}, connect{}, bounds{}, emit{}, landmarks{}, hud{};
    ComPtr<ID3D11Texture2D> texture;
    ComPtr<ID3D11DeviceContext> context;
    cudaGraphicsResource* registration = nullptr;
    uchar4* bgra = nullptr;
    uchar4* rgba = nullptr;
    Edge* rows = nullptr;
    Scene* scene = nullptr;
    Cell* cells = nullptr;
    PoseRow* poses = nullptr;

    // One ordered stream per offline worker. Two host inputs let the CPU
    // decode the next batch while the previous transfer and kernels run.
    int capacity = 1;
    cudaStream_t stream = nullptr;
    cudaGraphExec_t graph[2]{};
    uchar4* inputs = nullptr;
    Scene* results = nullptr;

    size_t frame_bytes() const { return size_t(width) * height * sizeof(uchar4); }

    ~Detector() {
        cudaSetDevice(device);
        if (stream) cudaStreamSynchronize(stream);
        for (auto exec : graph) if (exec) cudaGraphExecDestroy(exec);
        if (stream) cudaStreamDestroy(stream);
        if (results) cudaFreeHost(results);
        if (inputs) cudaFreeHost(inputs);
        if (poses) cudaFree(poses);
        if (registration) cudaGraphicsUnregisterResource(registration);
        if (bgra) cudaFree(bgra);
        if (rgba) cudaFree(rgba);
        if (rows) cudaFree(rows);
        if (scene) cudaFree(scene);
        if (cells) cudaFree(cells);
        if (library) cudaLibraryUnload(library);
    }
};

thread_local char message[512];

const char* error(const char* operation, cudaError_t code) {
    snprintf(message, sizeof(message), "%s: %s", operation, cudaGetErrorString(code));
    return message;
}
#define CHECK(call) do { auto code = (call); if (code != cudaSuccess) return error(#call, code); } while (0)

// The capture pool owns the source. Register a private, reusable copy once.
const char* attach(Detector& d, ID3D11Texture2D* source) {
    ComPtr<ID3D11Device> device;
    source->GetDevice(device.GetAddressOf());
    unsigned count = 0;
    CHECK(cudaD3D11GetDevices(&count, &d.device, 1, device.Get(), cudaD3D11DeviceListAll));
    if (count != 1) return "capture adapter does not correspond to one CUDA device";
    CHECK(cudaSetDevice(d.device));
    D3D11_TEXTURE2D_DESC desc{};
    source->GetDesc(&desc);
    if (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || desc.ArraySize != 1 ||
        desc.SampleDesc.Count != 1 || desc.MipLevels != 1)
        return "capture requires one single-sample BGRA8 texture";
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    desc.CPUAccessFlags = desc.MiscFlags = 0;
    HRESULT hr = device->CreateTexture2D(&desc, nullptr, d.texture.GetAddressOf());
    if (FAILED(hr)) {
        snprintf(message, sizeof(message), "CreateTexture2D failed (HRESULT 0x%08lx)", hr);
        return message;
    }
    device->GetImmediateContext(d.context.GetAddressOf());
    CHECK(cudaGraphicsD3D11RegisterResource(&d.registration, d.texture.Get(), cudaGraphicsRegisterFlagsNone));
    CHECK(cudaGraphicsResourceSetMapFlags(d.registration, cudaGraphicsMapFlagsReadOnly));
    CHECK(cudaMalloc(&d.bgra, size_t(desc.Width) * desc.Height * sizeof(uchar4)));
    return nullptr;
}

const char* import_frame(Detector& d, ID3D11Texture2D* source) {
    D3D11_TEXTURE2D_DESC desc{}, actual{};
    d.texture->GetDesc(&desc);
    source->GetDesc(&actual);
    if (desc.Width != actual.Width || desc.Height != actual.Height ||
        desc.Format != actual.Format || desc.Width < UINT(d.width) || desc.Height < UINT(d.height))
        return "capture geometry changed; restart capture";
    d.context->CopyResource(d.texture.Get(), source);
    CHECK(cudaGraphicsMapResources(1, &d.registration));
    cudaArray_t array{};
    auto status = cudaGraphicsSubResourceGetMappedArray(&array, d.registration, 0, 0);
    if (status == cudaSuccess) {
        size_t pitch = desc.Width * sizeof(uchar4);
        status = cudaMemcpy2DFromArray(d.bgra, pitch, array, 0, 0, pitch, desc.Height,
                                       cudaMemcpyDeviceToDevice);
    }
    // A failed copy must not leave the resource mapped.
    auto unmap = cudaGraphicsUnmapResources(1, &d.registration);
    if (status != cudaSuccess) return error("read mapped D3D11 texture", status);
    if (unmap != cudaSuccess) return error("unmap D3D11 texture", unmap);
    void* args[] = {&d.bgra, &desc.Width, &desc.Height, &d.rgba, &d.width, &d.height};
    dim3 grid((d.width + 31) / 32, (d.height + 7) / 8);
    CHECK(cudaLaunchKernel(d.normalize, grid, dim3(32, 8), args, 0, nullptr));
    return nullptr;
}

} // namespace

// Null error means success. Returned error text remains valid until the next
// call on this thread. Rust uniquely owns each detector after creation.
extern "C" const char* rush_create(int w, int h, ID3D11Texture2D* source, const char* ptx,
                                   int batch, Detector** out) {
    if (batch < 0 || batch > 32 || (source && batch)) return "invalid replay batch capacity";
    auto* d = new (std::nothrow) Detector{};
    if (!d) return "detector allocation failed";
    *out = d; // Caller destroys partial allocations on error too.
    d->width = w;
    d->height = h;
    d->capacity = batch ? batch : 1;
    if (source) {
        if (const char* err = attach(*d, source)) return err;
    } else {
        CHECK(cudaSetDevice(d->device));
    }
    CHECK(cudaLibraryLoadData(&d->library, ptx, nullptr, nullptr, 0, nullptr, nullptr, 0));
    CHECK(cudaLibraryGetKernel(&d->normalize, d->library, "normalize"));
    CHECK(cudaLibraryGetKernel(&d->find_rows, d->library, "find_rows"));
    CHECK(cudaLibraryGetKernel(&d->best_row, d->library, "best_row"));
    CHECK(cudaLibraryGetKernel(&d->classify, d->library, "classify"));
    CHECK(cudaLibraryGetKernel(&d->connect, d->library, "link_cells"));
    CHECK(cudaLibraryGetKernel(&d->bounds, d->library, "component_bounds"));
    CHECK(cudaLibraryGetKernel(&d->emit, d->library, "pickups"));
    CHECK(cudaLibraryGetKernel(&d->pose_rows, d->library, "pose_rows"));
    CHECK(cudaLibraryGetKernel(&d->landmarks, d->library, "landmarks"));
    CHECK(cudaLibraryGetKernel(&d->hud, d->library, "hud"));
    size_t count = d->capacity;
    CHECK(cudaMalloc(&d->rgba, count * d->frame_bytes()));
    CHECK(cudaMalloc(&d->rows, count * h * sizeof(Edge)));
    CHECK(cudaMalloc(&d->scene, count * sizeof(Scene)));
    CHECK(cudaMalloc(&d->cells, count * CELLS * sizeof(Cell)));
    CHECK(cudaMalloc(&d->poses, count * POSE_ROWS * sizeof(PoseRow)));
    if (batch) {
        CHECK(cudaStreamCreateWithFlags(&d->stream, cudaStreamNonBlocking));
        CHECK(cudaMallocHost(&d->inputs, 2 * count * d->frame_bytes()));
        CHECK(cudaMallocHost(&d->results, count * sizeof(Scene)));
        // Rust borrows the inputs as initialized mutable byte slices.
        std::memset(d->inputs, 0, 2 * count * d->frame_bytes());
    }
    return nullptr;
}

extern "C" void rush_destroy(Detector* d) { delete d; }

// Each image occupies one Y slice in every kernel. The live path uses
// the same kernels with a single slice on its original stream.
static const char* launch_scene(Detector* d, int count) {
    cudaStream_t stream = d->stream;
    CHECK(cudaMemsetAsync(d->scene, 0, count * sizeof(Scene), stream));
    void* rows[] = {&d->rgba, &d->width, &d->height, &d->rows};
    dim3 band(end_row(d->height) - first_row(d->height), count);
    CHECK(cudaLaunchKernel(d->find_rows, band, 128, rows, d->width, stream));
    void* best[] = {&d->rows, &d->height, &d->scene};
    CHECK(cudaLaunchKernel(d->best_row, dim3(1, count), 32, best, 0, stream));

    void* args[] = {&d->rgba, &d->width, &d->height, &d->scene, &d->cells};
    void* pose[] = {&d->rgba, &d->width, &d->height, &d->scene, &d->poses};
    void* cells[] = {&d->cells};
    dim3 groups((CELLS + 255) / 256, count);
    CHECK(cudaLaunchKernel(d->hud, dim3(1, count), 128, args, 0, stream));
    CHECK(cudaLaunchKernel(d->pose_rows, dim3((POSE_ROWS + 3) / 4, count), 128, pose, 0, stream));
    CHECK(cudaLaunchKernel(d->landmarks, dim3(3, count), 256, pose, 0, stream));
    CHECK(cudaLaunchKernel(d->classify, groups, 256, args, 0, stream));
    CHECK(cudaLaunchKernel(d->connect, groups, 256, cells, 0, stream));
    CHECK(cudaLaunchKernel(d->bounds, groups, 256, cells, 0, stream));
    CHECK(cudaLaunchKernel(d->emit, groups, 256, args, 0, stream));
    return nullptr;
}

extern "C" const char* rush_detect(Detector* d, ID3D11Texture2D* source,
                                   const uchar4* input, uchar4* save, Scene* output) {
    if (d->stream) return "batched detector needs a replay submission";
    CHECK(cudaSetDevice(d->device));
    size_t bytes = d->frame_bytes();
    if (source && d->registration) {
        if (const char* err = import_frame(*d, source)) return err;
    } else if (input && !d->registration) {
        CHECK(cudaMemcpy(d->rgba, input, bytes, cudaMemcpyHostToDevice));
    } else {
        return "unexpected frame source";
    }
    if (const char* err = launch_scene(d, 1)) return err;
    CHECK(cudaMemcpy(output, d->scene, sizeof(Scene), cudaMemcpyDeviceToHost));
    if (save) CHECK(cudaMemcpy(save, d->rgba, bytes, cudaMemcpyDeviceToHost));
    return nullptr;
}

extern "C" unsigned char* rush_batch_inputs(Detector* d) {
    return reinterpret_cast<unsigned char*>(d->inputs);
}

static const char* enqueue_batch(Detector* d, int slot, int count) {
    auto* src = reinterpret_cast<const unsigned char*>(d->inputs) + slot * d->capacity * d->frame_bytes();
    CHECK(cudaMemcpyAsync(d->rgba, src, count * d->frame_bytes(), cudaMemcpyHostToDevice, d->stream));
    if (const char* err = launch_scene(d, count)) return err;
    CHECK(cudaMemcpyAsync(d->results, d->scene, count * sizeof(Scene), cudaMemcpyDeviceToHost, d->stream));
    return nullptr;
}

extern "C" const char* rush_batch_submit(Detector* d, int slot, int count) {
    if (!d->stream || slot < 0 || slot > 1 || count < 1 || count > d->capacity)
        return "invalid replay submission";
    CHECK(cudaSetDevice(d->device));
    // The final short batch uses its actual size. Capture a reusable
    // full-batch graph per pinned input address, never pad a partial batch.
    if (count != d->capacity) return enqueue_batch(d, slot, count);
    auto& exec = d->graph[slot];
    if (!exec) {
        cudaGraph_t graph{};
        CHECK(cudaStreamBeginCapture(d->stream, cudaStreamCaptureModeThreadLocal));
        const char* err = enqueue_batch(d, slot, count);
        auto status = cudaStreamEndCapture(d->stream, &graph);
        if (!err && status == cudaSuccess)
            status = cudaGraphInstantiateWithFlags(&exec, graph, 0);
        if (graph) cudaGraphDestroy(graph);
        if (err) return err;
        if (status != cudaSuccess) return error("capture replay graph", status);
    }
    CHECK(cudaGraphLaunch(exec, d->stream));
    return nullptr;
}

extern "C" const char* rush_batch_collect(Detector* d, int count, Scene* output) {
    if (!d->stream || count < 1 || count > d->capacity) return "invalid replay result count";
    CHECK(cudaSetDevice(d->device));
    CHECK(cudaStreamSynchronize(d->stream));
    std::memcpy(output, d->results, count * sizeof(Scene));
    return nullptr;
}
