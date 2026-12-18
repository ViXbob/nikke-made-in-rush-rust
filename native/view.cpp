// Optional presentation only. Rendering uses the capture's normalized pixels
// and compact detections. Nothing is drawn into the target window.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <algorithm>
#include <cstdio>
#include <cstdint>
#include <new>
#include "terrain.h"

namespace {
using Microsoft::WRL::ComPtr;
constexpr int W = 1152, H = 768, X = 305, Y = 24, GAME = 542;
constexpr COLORREF bg = RGB(11, 16, 24), panel = RGB(18, 26, 38), line = RGB(46, 59, 75),
                   white = RGB(239, 246, 252), muted = RGB(150, 169, 192), mint = RGB(75, 240, 185),
                   sky = RGB(99, 200, 255), gold = RGB(255, 202, 74), pink = RGB(255, 107, 118),
                   violet = RGB(206, 149, 255), silver = RGB(202, 228, 255);

struct Info {
    int index, ms, space, live, scroll, vy;
    char decision[32], reason[32];
    int armed, landing, clear;
};
static_assert(sizeof(Info) == 100);

struct Viewer {
    HDC dc = nullptr;
    HBITMAP bitmap = nullptr;
    HGDIOBJ original = nullptr;
    HFONT fonts[5]{};
    unsigned char* bits = nullptr;
    HWND window = nullptr;
    bool com = false, mf = false;
    ComPtr<IMFSinkWriter> writer;
    DWORD stream = 0;

    ~Viewer() {
        writer.Reset();
        if (mf) MFShutdown();
        if (com) CoUninitialize();
        if (window && IsWindow(window)) DestroyWindow(window);
        if (original) SelectObject(dc, original);
        if (bitmap) DeleteObject(bitmap);
        if (dc) DeleteDC(dc);
        for (auto f : fonts)
            if (f) DeleteObject(f);
    }

    bool canvas(bool show) {
        dc = CreateCompatibleDC(nullptr);
        if (!dc) return false;
        BITMAPINFO header{};
        auto& b = header.bmiHeader;
        b.biSize = sizeof(b);
        b.biWidth = W;
        b.biHeight = -H;
        b.biPlanes = 1;
        b.biBitCount = 32;
        bitmap = CreateDIBSection(dc, &header, DIB_RGB_COLORS, (void**)&bits, nullptr, 0);
        if (!bitmap) return false;
        original = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT);
        int sizes[] = {14, 17, 21, 34, 15};
        for (int i = 0; i < 5; ++i) {
            fonts[i] = CreateFontW(-sizes[i], 0, 0, 0, i == 1 ? 500 : 700, FALSE, FALSE, FALSE,
                                   DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                                   ANTIALIASED_QUALITY, DEFAULT_PITCH, i == 4 ? L"Consolas" : L"Segoe UI");
            if (!fonts[i]) return false;
        }
        if (!show) return true;
        // A non-activating, separate preview preserves focus for manual play.
        RECT r{0, 0, W, H};
        DWORD style = WS_OVERLAPPEDWINDOW;
        AdjustWindowRect(&r, style, FALSE);
        window = CreateWindowExW(WS_EX_NOACTIVATE, L"STATIC", L"MADE IN RUSH  /  CUDA preview", style,
                                 CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, nullptr,
                                 nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!window) return false;
        ShowWindow(window, SW_SHOWNOACTIVATE);
        return true;
    }
    void show() {
        if (!window || !IsWindow(window)) return;
        MSG msg{};
        while (PeekMessageW(&msg, window, 0, 0, PM_REMOVE)) {
            DispatchMessageW(&msg);
            if (!IsWindow(window)) {
                window = nullptr;
                return;
            }
        }
        RECT r{};
        GetClientRect(window, &r);
        HDC dst = GetDC(window);
        if (dst) {
            SetStretchBltMode(dst, COLORONCOLOR);
            StretchBlt(dst, 0, 0, r.right, r.bottom, dc, 0, 0, W, H, SRCCOPY);
            ReleaseDC(window, dst);
        }
    }

    void rect(int x, int y, int w, int h, COLORREF color) {
        RECT r{x, y, x + w, y + h};
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, (HBRUSH)GetStockObject(DC_BRUSH));
    }
    void label(int x, int y, int font, COLORREF color, const char* str, bool end = false) {
        SelectObject(dc, fonts[font]);
        SetTextColor(dc, color);
        SetTextAlign(dc, TA_TOP | (end ? TA_RIGHT : TA_LEFT));
        TextOutA(dc, x, y, str, (int)strlen(str));
    }
    void pair(int x, int y, const char* title, int n, const char* unit = "", COLORREF color = white) {
        char value[48];
        if (n == INT_MIN)
            strcpy_s(value, "--");
        else
            snprintf(value, sizeof(value), "%d%s", n, unit);
        label(x, y, 1, muted, title);
        label(x + 238, y + 2, 4, color, value, true);
    }
    void corners(int l, int t, int r, int b, COLORREF color, int size, int stroke = 2) {
        for (int x : {l, r - size})
            for (int y : {t, b - stroke})
                rect(x, y, size, stroke, color);
        for (int x : {l, r - stroke})
            for (int y : {t, b - size})
                rect(x, y, stroke, size, color);
    }
    void tag(int x, int y, const char* name, int quality, COLORREF color) {
        char txt[48];
        snprintf(txt, sizeof(txt), "%s %d", name, quality);
        int w = 12 + int(strlen(txt)) * 9;
        x = std::clamp(x, X + 2, X + GAME - w - 2);
        rect(x, y, w, 21, bg);
        rect(x, y, 3, 21, color);
        label(x + 7, y + 2, 4, color, txt);
    }

    void draw(const unsigned char* rgba, int w, int h, const Scene& scene, const Info& info) {
        // Omit window chrome and replace the non-playable side margins.
        rect(0, 0, W, H, bg);
        GdiFlush();
        for (int y = 0; y < 720; ++y) {
            int j = (y + 20) * h / 740;
            auto dst = bits + 4 * ((y + Y) * W + X);
            for (int x = 0; x < GAME; ++x, dst += 4) {
                int i = std::clamp((w * 370 + (x - GAME / 2) * h + 370) / 740, 0, w - 1);
                const auto src = rgba + 4 * (j * w + i);
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
        }
        int counts[KIND_COUNT]{};
        const Mark* first[KIND_COUNT]{};
        int saved = SaveDC(dc);
        IntersectClipRect(dc, X, Y, X + GAME, Y + 720);
        for (int i = 0; i < scene.count; ++i) {
            auto& m = scene.marks[i];
            int k = m.kind;
            if (k < 1 || k >= KIND_COUNT) continue;
            ++counts[k];
            if (!first[k]) first[k] = &m;
            int l = X + GAME / 2 + (m.left - w / 2) * 740 / h, r = X + GAME / 2 + (m.right - w / 2) * 740 / h;
            int t = Y - 20 + m.top * 740 / h, b = Y - 20 + m.bottom * 740 / h;
            int x = (l + r) / 2, y = (t + b) / 2;
            switch (k) {
            case PLAYER:
                corners(l, t, r, b, mint, 10);
                tag(l, t - 25, "ADE", m.quality, mint);
                break;
            case FEET:
                rect(x - 12, y, 25, 3, mint);
                rect(x - 1, y - 5, 3, 10, mint);
                break;
            case FLOOR:
                rect(l, t, r - l, 3, mint);
                rect(l, t - 7, 3, 10, mint);
                rect(r - 3, t - 7, 3, 10, mint);
                break;
            case GAP:
                for (int z = l; z < r; z += 11)
                    rect(z, t, std::min(6, r - z), 3, pink);
                if (r - l > 78) tag(x - 35, t + 14, "GAP", m.quality, pink);
                break;
            case LASER:
                corners(l, t, r, b, pink, 9);
                if (r - l > 95) tag(l, t - 24, "LASER", m.quality, pink);
                break;
            case OBSTACLE:
                corners(l, t, r, b, pink, 8);
                tag(l, t - 23, "OBSTACLE", m.quality, pink);
                break;
            case ANCHOR:
                corners(x - 15, y - 15, x + 16, y + 16, sky, 9, 3);
                rect(x - 6, y, 13, 2, sky);
                rect(x, y - 6, 2, 13, sky);
                tag(x - 42, y - 49, "ANCHOR", m.quality, sky);
                break;
            case HOOK:
                corners(l, t, r, b, gold, 7);
                break;
            case HEALING:
                corners(l, t, r, b, mint, 7);
                tag(l, t - 23, "HEALING", m.quality, mint);
                break;
            case GOLD:
            case SILVER:
                corners(l, t, r, b, k == GOLD ? gold : silver, 5, 1);
                break;
            case FRAGMENT:
            case SHIELD:
            case MAGNET:
            case CHOCOLATE:
                corners(l, t, r, b, violet, 9);
                tag(l, t - 23, k == FRAGMENT ? "MAP" : k == SHIELD ? "SHIELD" :
                               k == MAGNET ? "MAGNET" : "CHOCOLATE", m.quality, violet);
                break;
            }
        }
        if (info.landing >= 209 && info.landing < 751) {
            int x = X + info.landing - 209, y = Y + 582 - 20;
            COLORREF color = info.clear ? mint : gold;
            rect(x - 2, y - 35, 5, 22, bg);
            rect(x - 1, y - 34, 3, 22, color);
            for (int j = 0; j < 9; ++j) rect(x - 8 + j, y - 13 + j, 17 - 2 * j, 1, color);
        }
        RestoreDC(dc, saved);

        char tmp[64];
        constexpr int L = 32, R = 881;
        for (int i = 0; i < 3; ++i) {
            rect(L + i * 8, 36, 5, 18, gold);
            rect(L + 3 + i * 8, 30, 5, 9, gold);
        }
        label(L + 36, 29, 2, white, "MADE IN RUSH");
        label(L, 74, 0, muted, info.live ? "CUDA    /    LIVE PREVIEW" : "CUDA    /    REPLAY");
        rect(L, 113, 238, 1, line);
        snprintf(tmp, sizeof(tmp), "%02d:%02d.%03d", info.ms / 60000, info.ms / 1000 % 60, info.ms % 1000);
        label(L, 138, 3, white, tmp);
        snprintf(tmp, sizeof(tmp), "FRAME   %04d", info.index);
        label(L, 189, 4, muted, tmp);
        rect(L, 229, 238, 1, line);
        label(L, 254, 0, mint, "PLAYER");
        if (first[FEET]) {
            auto& p = *first[FEET];
            snprintf(tmp, sizeof(tmp), "%d, %d", (p.left + p.right) / 2, (p.top + p.bottom) / 2);
            label(L, 286, 1, muted, "Contact X, Y");
            label(L + 238, 288, 4, white, tmp, true);
        } else
            pair(L, 286, "Contact X, Y", INT_MIN);
        pair(L, 319, "Vertical speed", info.vy, " px/s");
        pair(L, 352, "Scroll", info.scroll, " px/s");
        pair(L, 385, "Player match", first[PLAYER] ? first[PLAYER]->quality : INT_MIN, " / 100", mint);
        rect(L, 432, 238, 1, line);
        label(L, 457, 0, muted, info.live && info.decision[0] ? "PROPOSED INPUT" : "MANUAL INPUT");
        rect(L, 490, 238, 49, info.space == 1 ? mint : panel);
        label(L + 14, 504, 1, info.space == 1 ? bg : white, info.live && info.decision[0] ? "Key" : "Space");
        label(L + 224, 506, 4, info.space == 1 ? bg : muted,
              info.space < 0    ? "UNKNOWN"
              : info.space == 1 ? "DOWN"
                                : "UP",
              true);
        if (info.decision[0]) {
            label(L, 561, 0, info.armed ? pink : sky, info.armed ? "AUTO   /   F12 TO STOP" : "DECISION PREVIEW");
            label(L, 589, 1, white, info.decision);
            label(L, 621, 4, muted, info.reason);
            pair(L, 650, "Landing X", info.landing < 0 ? INT_MIN : info.landing, "", info.clear ? mint : gold);
        } else {
            label(L, 575, 0, muted, "VISIBLE EFFECTS");
            pair(L, 608, "Shield", counts[BUBBLE], "", sky);
            pair(L, 642, "Hook", counts[HOOK], "", gold);
        }
        rect(L, 692, 238, 1, line);
        label(L, 712, 4, info.armed ? pink : muted,
              info.armed ? "INPUT ENABLED" : "READ ONLY   /   60 FPS TARGET");

        label(R, 32, 0, gold, scene.total_score >= 0 ? "TOTAL SCORE" : "GAME HUD");
        if (scene.total_score >= 0)
            snprintf(tmp, sizeof(tmp), "%d", scene.total_score);
        else if (scene.metres >= 0)
            snprintf(tmp, sizeof(tmp), "%d m", scene.metres);
        else
            strcpy_s(tmp, "--");
        label(R, 65, 3, white, tmp);
        pair(R, 127, "Gold", scene.gold < 0 ? INT_MIN : scene.gold, "", gold);
        pair(R, 160, "Silver", scene.silver < 0 ? INT_MIN : scene.silver, "", silver);
        bool rush = scene.rush >= 0;
        int level = rush ? scene.rush : scene.hp;
        pair(R, 210, rush ? "Rush" : "HP", level < 0 ? INT_MIN : level, "%", sky);
        rect(R, 241, 238, 7, line);
        if (level >= 0) rect(R, 241, 238 * level / 100, 7, sky);
        pair(R, 274, "Fragments", scene.fragments < 0 ? INT_MIN : scene.fragments, " / 4");
        for (int j = 0; j < 4; ++j)
            rect(R + j * 61, 306, 55, 6, j < scene.fragments ? violet : line);
        rect(R, 349, 238, 1, line);
        label(R, 373, 0, white, "ON SCREEN");
        const char* names[] = {"Platforms",  "Gaps",         "Lasers / obstacles", "Chandeliers",
                               "Gold coins", "Silver coins", "Special items"};
        int values[] = {counts[FLOOR],
                        counts[GAP],
                        counts[LASER] + counts[OBSTACLE],
                        counts[ANCHOR],
                        counts[GOLD],
                        counts[SILVER],
                        counts[FRAGMENT] + counts[SHIELD] + counts[MAGNET] + counts[CHOCOLATE]};
        COLORREF colors[] = {mint, pink, pink, sky, gold, silver, violet};
        for (int i = 0; i < 7; ++i) {
            int y = 412 + i * 37;
            rect(R, y + 7, 8, 8, colors[i]);
            label(R + 21, y, 1, muted, names[i]);
            snprintf(tmp, sizeof(tmp), "%d", values[i]);
            label(R + 238, y + 2, 4, white, tmp, true);
        }
        rect(R, 692, 238, 1, line);
        label(R, 712, 0, muted, "Tags show match quality, 0 to 100");
        GdiFlush();
    }

#define MF_CHECK(call)                                                                                       \
    do {                                                                                                     \
        HRESULT hr = (call);                                                                                 \
        if (FAILED(hr)) return hr;                                                                           \
    } while (0)
    HRESULT open(const wchar_t* path) {
        MF_CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        com = true;
        MF_CHECK(MFStartup(MF_VERSION));
        mf = true;
        ComPtr<IMFByteStream> file;
        MF_CHECK(
            MFCreateFile(MF_ACCESSMODE_WRITE, MF_OPENMODE_FAIL_IF_EXIST, MF_FILEFLAGS_NONE, path, &file));
        MF_CHECK(MFCreateSinkWriterFromURL(path, file.Get(), nullptr, &writer));
        ComPtr<IMFMediaType> video;
        MF_CHECK(MFCreateMediaType(&video));
        MF_CHECK(video->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        MF_CHECK(video->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264));
        MF_CHECK(video->SetUINT32(MF_MT_AVG_BITRATE, 12000000));
        MF_CHECK(video->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        MF_CHECK(MFSetAttributeSize(video.Get(), MF_MT_FRAME_SIZE, W, H));
        MF_CHECK(MFSetAttributeRatio(video.Get(), MF_MT_FRAME_RATE, 60, 1));
        MF_CHECK(MFSetAttributeRatio(video.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
        MF_CHECK(writer->AddStream(video.Get(), &stream));
        // The sink retains the output type. The encoder input needs a
        // distinct object so changing its subtype cannot modify the sink.
        ComPtr<IMFMediaType> input;
        MF_CHECK(MFCreateMediaType(&input));
        MF_CHECK(video->CopyAllItems(input.Get()));
        MF_CHECK(input->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_NV12));
        MF_CHECK(writer->SetInputMediaType(stream, input.Get(), nullptr));
        return writer->BeginWriting();
    }

    HRESULT encode(int64_t time, int64_t duration) {
        constexpr int len = W * H * 3 / 2;
        ComPtr<IMFMediaBuffer> buffer;
        MF_CHECK(MFCreateMemoryBuffer(len, &buffer));
        BYTE* data = nullptr;
        MF_CHECK(buffer->Lock(&data, nullptr, nullptr));
        // Convert the already annotated display surface to top-down NV12.
        for (int y = 0; y < H; ++y) {
            auto p = bits + 4 * y * W;
            auto uv = data + W * H + (y / 2) * W;
            for (int x = 0; x < W; ++x, p += 4) {
                int b = p[0], g = p[1], r = p[2];
                data[y * W + x] = 16 + ((66 * r + 129 * g + 25 * b + 128) >> 8);
                if (!(x % 2 || y % 2)) {
                    const auto q = p + 4 * W;
                    b = (b + p[4] + q[0] + q[4]) / 4;
                    g = (g + p[5] + q[1] + q[5]) / 4;
                    r = (r + p[6] + q[2] + q[6]) / 4;
                    uv[x] = 128 + ((-38 * r - 74 * g + 112 * b + 128) >> 8);
                    uv[x + 1] = 128 + ((112 * r - 94 * g - 18 * b + 128) >> 8);
                }
            }
        }
        MF_CHECK(buffer->Unlock());
        MF_CHECK(buffer->SetCurrentLength(len));
        ComPtr<IMFSample> sample;
        MF_CHECK(MFCreateSample(&sample));
        MF_CHECK(sample->AddBuffer(buffer.Get()));
        MF_CHECK(sample->SetSampleTime(time * 10));
        MF_CHECK(sample->SetSampleDuration(duration * 10));
        return writer->WriteSample(stream, sample.Get());
    }
};
} // namespace

// All entry points are called on the creating thread. Sink timestamps
// arrive in microseconds relative to the first frame of the recording.
extern "C" HRESULT rush_view_open(bool show, const wchar_t* movie, Viewer** out) {
    Viewer* v = new (std::nothrow) Viewer{};
    *out = v;
    if (!v) return E_OUTOFMEMORY;
    if (!v->canvas(show)) return E_FAIL;
    return movie ? v->open(movie) : S_OK;
}
extern "C" HRESULT rush_view_draw(Viewer* v, const unsigned char* rgba, int w, int h, const Scene* scene,
                                  const Info* info, unsigned char* png) {
    v->draw(rgba, w, h, *scene, *info);
    if (png) {
        for (int i = 0; i < W * H * 4; i += 4) {
            png[i] = v->bits[i + 2];
            png[i + 1] = v->bits[i + 1];
            png[i + 2] = v->bits[i];
            png[i + 3] = 255;
        }
    }
    v->show();
    return S_OK;
}
extern "C" HRESULT rush_view_encode(Viewer* v, int64_t time, int64_t duration) {
    return v->encode(time, duration);
}
extern "C" HRESULT rush_view_finish(Viewer* v) {
    return v->writer ? v->writer->Finalize() : S_OK;
}
extern "C" void rush_view_destroy(Viewer* v) {
    delete v;
}
