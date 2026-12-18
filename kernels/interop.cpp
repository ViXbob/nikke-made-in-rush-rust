#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <cuda_runtime.h>
#include <cuda_d3d11_interop.h>
#include <wrl/client.h>
#include <cstdio>
#include <new>

using Microsoft::WRL::ComPtr;

#include "terrain.h"

namespace {
struct Detector {
    int width, height, device = 0;
    cudaLibrary_t library = nullptr;
    cudaKernel_t normalize{}, find_rows{}, best_row{};
    cudaKernel_t classify{}, connect{}, bounds{}, emit{}, landmarks{}, hud{};
    ComPtr<ID3D11Texture2D> texture;
    ComPtr<ID3D11DeviceContext> context;
    cudaGraphicsResource* registration = nullptr;
    uchar4* bgra = nullptr;
    uchar4* rgba = nullptr;
    Edge* rows = nullptr;
    Scene* scene = nullptr;
    Cell* cells = nullptr;

    ~Detector() {
        cudaSetDevice(device);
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
extern "C" const char* rush_create(int w, int h, ID3D11Texture2D* source, const char* ptx, Detector** out) {
    auto* d = new (std::nothrow) Detector{};
    if (!d) return "detector allocation failed";
    *out = d; // Caller destroys partial allocations on error too.
    d->width = w;
    d->height = h;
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
    CHECK(cudaLibraryGetKernel(&d->landmarks, d->library, "landmarks"));
    CHECK(cudaLibraryGetKernel(&d->hud, d->library, "hud"));
    CHECK(cudaMalloc(&d->rgba, size_t(w) * h * sizeof(uchar4)));
    CHECK(cudaMalloc(&d->rows, h * sizeof(Edge)));
    CHECK(cudaMalloc(&d->scene, sizeof(Scene)));
    CHECK(cudaMalloc(&d->cells, CELLS * sizeof(Cell)));
    return nullptr;
}

extern "C" void rush_destroy(Detector* d) { delete d; }

extern "C" const char* rush_detect(Detector* d, ID3D11Texture2D* source,
                                   const uchar4* input, uchar4* save, Scene* output) {
    CHECK(cudaSetDevice(d->device));
    size_t bytes = size_t(d->width) * d->height * sizeof(uchar4);
    if (source && d->registration) {
        if (const char* err = import_frame(*d, source)) return err;
    } else if (input && !d->registration) {
        CHECK(cudaMemcpy(d->rgba, input, bytes, cudaMemcpyHostToDevice));
    } else {
        return "unexpected frame source";
    }
    void* rows[] = {&d->rgba, &d->width, &d->height, &d->rows};
    CHECK(cudaLaunchKernel(d->find_rows, d->height, 128, rows, d->width, nullptr));
    CHECK(cudaMemset(d->scene, 0, sizeof(Scene)));
    // Edge is the first field in Scene. Keep the stored Phase 1 result stable.
    void* best[] = {&d->rows, &d->height, &d->scene};
    CHECK(cudaLaunchKernel(d->best_row, 1, 1, best, 0, nullptr));
    void* args[] = {&d->rgba, &d->width, &d->height, &d->scene, &d->cells};
    void* cells[] = {&d->cells};
    int groups = (CELLS + 255) / 256;
    CHECK(cudaLaunchKernel(d->hud, 1, 128, args, 0, nullptr));
    CHECK(cudaLaunchKernel(d->landmarks, 3, 256, args, 0, nullptr));
    CHECK(cudaLaunchKernel(d->classify, groups, 256, args, 0, nullptr));
    CHECK(cudaLaunchKernel(d->connect, groups, 256, cells, 0, nullptr));
    CHECK(cudaLaunchKernel(d->bounds, groups, 256, cells, 0, nullptr));
    CHECK(cudaLaunchKernel(d->emit, groups, 256, args, 0, nullptr));
    CHECK(cudaMemcpy(output, d->scene, sizeof(Scene), cudaMemcpyDeviceToHost));
    if (save) CHECK(cudaMemcpy(save, d->rgba, bytes, cudaMemcpyDeviceToHost));
    return nullptr;
}
