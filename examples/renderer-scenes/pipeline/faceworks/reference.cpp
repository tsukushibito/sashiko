// Included at the end of the locally built FaceWorks sample. Render directly
// to a floating-point target, without a window, GUI or driver-selected MSAA.
#include <wrl/client.h>
#pragma comment(lib, "d3d11.lib")
using Microsoft::WRL::ComPtr;

static HRESULT capture() {
    D3D_FEATURE_LEVEL level;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    HRESULT hr;
    V_RETURN(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
        D3D11_SDK_VERSION, &device, &level, &context));
    captureDevice = device.Get();
    captureContext = context.Get();
    if (level < D3D_FEATURE_LEVEL_11_0) return E_NOTIMPL;
    wchar_t media[MAX_PATH];
    auto len = GetEnvironmentVariableW(L"FACEWORKS_MEDIA", media, MAX_PATH);
    if (!len || len >= MAX_PATH) return E_INVALIDARG;
    V_RETURN(DXUTSetMediaSearchPath(media));
    V_RETURN(InitScene());
    g_ShowGUI = g_ShowText = g_bTessellation = false;
    g_renderMethod = RM_SSSAndDeep;
    ComPtr<ID3D11Texture2D> hdr, depth, staging;
    ComPtr<ID3D11DepthStencilView> dsv;
    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = captureWidth;
    desc.Height = captureHeight;
    desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
    desc.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET;
    V_RETURN(device->CreateTexture2D(&desc, nullptr, &hdr));
    V_RETURN(device->CreateRenderTargetView(hdr.Get(), nullptr, &g_pRtvNonSrgb));
    desc.BindFlags = 0;
    desc.Usage = D3D11_USAGE_STAGING;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    V_RETURN(device->CreateTexture2D(&desc, nullptr, &staging));
    desc.BindFlags = D3D11_BIND_DEPTH_STENCIL;
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.CPUAccessFlags = 0;
    desc.Format = DXGI_FORMAT_D24_UNORM_S8_UINT;
    V_RETURN(device->CreateTexture2D(&desc, nullptr, &depth));
    V_RETURN(device->CreateDepthStencilView(depth.Get(), nullptr, &dsv));
    captureDepth = dsv.Get();
    FILE* input;
    if (fopen_s(&input, "shots.txt", "r")) return E_FAIL;
    XMFLOAT3 eye, target;
    float fov;
    int lee;
    unsigned index = 0;
    while (fscanf_s(input, "%d%f%f%f%f%f%f%f%f%f%f", &lee,
        &eye.x, &eye.y, &eye.z, &target.x, &target.y, &target.z, &fov,
        &g_radYawDirectionalLight, &g_radPitchDirectionalLight, &g_directionalLightBrightness) == 11) {
        g_pSceneCur = lee ? static_cast<CScene*>(&g_sceneLPSHead) : &g_sceneDigitalIra;
        captureEye = XMLoadFloat3(&eye);
        captureView = XMMatrixLookAtRH(captureEye, XMLoadFloat3(&target), XMVectorSet(0,1,0,0));
        captureProj = XMMatrixPerspectiveFovRH(fov, float(captureWidth)/captureHeight, 1.f, 500.f);
        OnD3D11FrameRender(device.Get(), context.Get(), 0.0, 0.f, nullptr);
        context->ClearState();
        context->CopyResource(staging.Get(), hdr.Get());
        D3D11_MAPPED_SUBRESOURCE map;
        V_RETURN(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map));
        char filename[64];
        sprintf_s(filename, "capture-%u.rgba16f", index++);
        FILE* output;
        if (fopen_s(&output, filename, "wb")) return E_FAIL;
        for (UINT y = 0; y < captureHeight; ++y) {
            const auto line = static_cast<const unsigned char*>(map.pData) + y * map.RowPitch;
            if (fwrite(line, 8, captureWidth, output) != captureWidth) return E_FAIL;
        }
        if (fclose(output)) return E_FAIL;
        context->Unmap(staging.Get(), 0);
    }
    fclose(input);
    SAFE_RELEASE(g_pRtvNonSrgb);
    OnD3D11DestroyDevice(nullptr);
    return index ? S_OK : E_FAIL;
}

int WINAPI wWinMain(HINSTANCE, HINSTANCE, LPWSTR, int) {
    auto hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) return int(hr);
    hr = capture();
    CoUninitialize();
    return int(hr);
}
