// Standalone D3D12 geometry experiment for trusted Studio exports. Run on
// the same adapter as the game. No engine or release build depends on it.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <array>
#include <cstdint>
#include <cmath>
#include <cstring>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>
#pragma comment(lib, "d3d12.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "d3dcompiler.lib")
using Microsoft::WRL::ComPtr;
using Resource = ComPtr<ID3D12Resource>;
using Blob = ComPtr<ID3DBlob>;
using std::vector;

void check(HRESULT hr) {
    if (FAILED(hr)) {
        std::cerr << "HRESULT " << std::hex << hr << "\n";
        throw std::runtime_error("D3D12 error");
    }
}
template <class T> T read(std::ifstream &in) {
    T v{};
    in.read(reinterpret_cast<char *>(&v), sizeof(v));
    return v;
}
constexpr UINT W = 1920, H = 1080, TX = 1024, MIPS = 11;
constexpr UINT IMAGE = W * H * 4;
constexpr DXGI_FORMAT COLOR = DXGI_FORMAT_R8G8B8A8_UNORM;
constexpr DXGI_FORMAT DEPTH = DXGI_FORMAT_D32_FLOAT;
constexpr DXGI_FORMAT SRGB = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;
constexpr auto VERTEX = D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER;
constexpr auto INDEX = D3D12_RESOURCE_STATE_INDEX_BUFFER;
constexpr auto STORAGE = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

enum Geometry : UINT { Broadleaf, Cedar, CedarTip };
struct Header {
    UINT kind, forms, shoots, local, leaves, indices;
    float height;
    UINT vertices() const { return kind == CedarTip ? 6u : kind == Cedar ? 3u : 7u; }
    UINT indexCount() const { return kind == CedarTip ? 15u : kind == Cedar ? 3u : 18u; }
};
struct Form {
    UINT start, count, first, size;
};
struct Data {
    UINT first, offset;
    float height, angle, distance;
};

struct Study {
    Header h{};
    vector<Form> forms;
    ComPtr<ID3D12Device> device;
    ComPtr<ID3D12CommandAllocator> allocator;
    ComPtr<ID3D12GraphicsCommandList> list;
    ComPtr<ID3D12CommandQueue> queue;
    ComPtr<ID3D12RootSignature> signature;
    ComPtr<ID3D12DescriptorHeap> view, color, depth;
    ComPtr<ID3D12Fence> fence;
    ComPtr<ID3D12QueryHeap> times;
    ComPtr<ID3D12PipelineState> programs[4];
    UINT64 serial = 0, frequency = 0;
    Resource render, z, texture, frames, params, local, dense, index, reference, capture, results;
    vector<Resource> temp;
    D3D12_CPU_DESCRIPTOR_HANDLE rtv{}, dsv{};
    UINT stride = 0;

    void open(bool validate) {
        if (validate) {
            ComPtr<ID3D12Debug> layer;
            check(D3D12GetDebugInterface(IID_PPV_ARGS(&layer)));
            layer->EnableDebugLayer();
        }
        ComPtr<IDXGIFactory6> factory;
        check(CreateDXGIFactory2(0, IID_PPV_ARGS(&factory)));
        ComPtr<IDXGIAdapter1> adapter;
        check(factory->EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                                                  IID_PPV_ARGS(&adapter)));
        DXGI_ADAPTER_DESC1 info{};
        check(adapter->GetDesc1(&info));
        if (info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)
            throw std::runtime_error("software adapter");
        std::wcerr << L"GPU " << info.Description << L"\n";
        check(D3D12CreateDevice(adapter.Get(), D3D_FEATURE_LEVEL_12_0, IID_PPV_ARGS(&device)));
        D3D12_COMMAND_QUEUE_DESC q{};
        check(device->CreateCommandQueue(&q, IID_PPV_ARGS(&queue)));
        check(queue->GetTimestampFrequency(&frequency));
        check(device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator)));
        check(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator.Get(), nullptr,
                                        IID_PPV_ARGS(&list)));
        check(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence)));
        D3D12_QUERY_HEAP_DESC query{D3D12_QUERY_HEAP_TYPE_TIMESTAMP, 8, 0};
        check(device->CreateQueryHeap(&query, IID_PPV_ARGS(&times)));
    }
    void submit() {
        check(list->Close());
        ID3D12CommandList *commands[] = {list.Get()};
        queue->ExecuteCommandLists(1, commands);
        check(queue->Signal(fence.Get(), ++serial));
        check(fence->SetEventOnCompletion(serial, nullptr));
        check(device->GetDeviceRemovedReason());
        check(allocator->Reset());
        check(list->Reset(allocator.Get(), nullptr));
    }
    Resource memory(D3D12_RESOURCE_DESC desc, D3D12_RESOURCE_STATES state,
                    D3D12_HEAP_TYPE type = D3D12_HEAP_TYPE_DEFAULT) {
        D3D12_HEAP_PROPERTIES heap{};
        heap.Type = type;
        heap.CreationNodeMask = 1;
        heap.VisibleNodeMask = 1;
        Resource r;
        D3D12_CLEAR_VALUE clear{};
        clear.Format = desc.Format;
        if (desc.Format == DEPTH)
            clear.DepthStencil.Depth = 1;
        check(device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state,
                                              desc.Flags ? &clear : nullptr, IID_PPV_ARGS(&r)));
        return r;
    }
    Resource buffer(UINT64 bytes, D3D12_HEAP_TYPE type = D3D12_HEAP_TYPE_DEFAULT) {
        D3D12_RESOURCE_DESC desc{};
        desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
        desc.Width = bytes;
        desc.Height = desc.DepthOrArraySize = 1;
        desc.MipLevels = 1;
        desc.SampleDesc.Count = 1;
        desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
        // Default buffers are promoted by the first CopyBufferRegion.
        auto initial = D3D12_RESOURCE_STATE_COMMON;
        if (type == D3D12_HEAP_TYPE_UPLOAD)
            initial = D3D12_RESOURCE_STATE_GENERIC_READ;
        if (type == D3D12_HEAP_TYPE_READBACK)
            initial = D3D12_RESOURCE_STATE_COPY_DEST;
        return memory(desc, initial, type);
    }
    void transition(Resource &r, D3D12_RESOURCE_STATES a, D3D12_RESOURCE_STATES b) {
        D3D12_RESOURCE_BARRIER barrier{};
        barrier.Transition = {r.Get(), D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, a, b};
        list->ResourceBarrier(1, &barrier);
    }
    enum class Check { None, Controls, Indices };
    // The two root SRVs are direct GPU addresses. Check all indices and
    // dense frame references once during import, before any shader runs.
    void validate(const void *data, Check kind) const {
        if (kind == Check::Controls) {
            for (UINT i = 0; i < h.leaves; ++i) {
                float tag;
                std::memcpy(&tag, static_cast<const char *>(data) + i * 48 + 44, sizeof(tag));
                if (!(tag >= 0 && tag < float(h.shoots * 16)) || tag != std::floor(tag))
                    throw std::runtime_error("invalid shoot address");
            }
        } else if (kind == Check::Indices) {
            const UINT n = h.vertices();
            for (UINT i = 0; i < h.leaves * h.indices; ++i) {
                UINT vertex;
                std::memcpy(&vertex, static_cast<const char *>(data) + i * sizeof(vertex), sizeof(vertex));
                if (vertex / n != i / h.indices)
                    throw std::runtime_error("invalid vertex address");
            }
        }
    }
    Resource stream(std::ifstream &in, UINT bytes, D3D12_RESOURCE_STATES state,
                    Check kind = Check::None) {
        auto stage = buffer(bytes, D3D12_HEAP_TYPE_UPLOAD);
        void *p = nullptr;
        D3D12_RANGE empty{0, 0};
        check(stage->Map(0, &empty, &p));
        in.read(static_cast<char *>(p), bytes);
        validate(p, kind);
        stage->Unmap(0, nullptr);
        auto gpu = buffer(bytes);
        list->CopyBufferRegion(gpu.Get(), 0, stage.Get(), 0, bytes);
        temp.push_back(stage);
        transition(gpu, D3D12_RESOURCE_STATE_COPY_DEST, state);
        return gpu;
    }
    void target() {
        auto heap = [&](D3D12_DESCRIPTOR_HEAP_TYPE type, auto &result) {
            D3D12_DESCRIPTOR_HEAP_DESC d{};
            d.Type = type;
            d.NumDescriptors = 1;
            if (type == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
                d.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
            check(device->CreateDescriptorHeap(&d, IID_PPV_ARGS(&result)));
            return result->GetCPUDescriptorHandleForHeapStart();
        };
        rtv = heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, color);
        dsv = heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV, depth);
        heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, view);
        D3D12_RESOURCE_DESC d{};
        d.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        d.Width = W;
        d.Height = H;
        d.DepthOrArraySize = 1;
        d.MipLevels = 1;
        d.SampleDesc.Count = 1;
        d.Format = COLOR;
        d.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        render = memory(d, D3D12_RESOURCE_STATE_RENDER_TARGET);
        device->CreateRenderTargetView(render.Get(), nullptr, rtv);
        d.Format = DEPTH;
        d.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        z = memory(d, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        device->CreateDepthStencilView(z.Get(), nullptr, dsv);
        results = buffer(8 * sizeof(UINT64), D3D12_HEAP_TYPE_READBACK);
        capture = buffer(IMAGE * 4, D3D12_HEAP_TYPE_READBACK);
    }
    void load(std::ifstream &in) {
        h = read<Header>(in);
        if (!h.forms || !h.local || !h.leaves || !h.shoots || !std::isfinite(h.height) ||
            h.height <= 0 || h.forms > 96 || h.local > 100000 || h.leaves > 2000000 ||
            h.shoots > 65536 || h.kind > CedarTip || h.indices != h.indexCount())
            throw std::runtime_error("invalid header");
        stride = h.vertices() * 48;
        UINT64 total = 0;
        for (UINT i = 0; i < h.forms; ++i) {
            auto form = read<Form>(in);
            if (!form.size || !form.count || UINT64(form.first) + form.size > h.local ||
                UINT64(form.start) + form.count > h.shoots)
                throw std::runtime_error("invalid group");
            forms.push_back(form);
            total += UINT64(form.count) * form.size;
        }
        if (total != h.leaves)
            throw std::runtime_error("wrong number of leaves");
        frames = stream(in, h.shoots * 48, STORAGE);
        params = stream(in, h.local * 48, STORAGE);
        local = stream(in, h.local * stride, VERTEX);
        dense = stream(in, h.leaves * 48, STORAGE, Check::Controls);
        index = stream(in, h.leaves * h.indices * 4, INDEX, Check::Indices);
        reference = stream(in, h.leaves * stride, VERTEX);

        D3D12_RESOURCE_DESC d{};
        d.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        d.Width = TX;
        d.Height = TX;
        d.DepthOrArraySize = 1;
        d.SampleDesc.Count = 1;
        d.Format = SRGB;
        d.MipLevels = MIPS;
        texture = memory(d, D3D12_RESOURCE_STATE_COPY_DEST);
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT footprint[MIPS]{};
        UINT64 bytes = 0;
        device->GetCopyableFootprints(&d, 0, MIPS, 0, footprint, nullptr, nullptr, &bytes);
        auto staging = buffer(bytes, D3D12_HEAP_TYPE_UPLOAD);
        void *p;
        D3D12_RANGE empty{0, 0};
        check(staging->Map(0, &empty, &p));
        for (UINT i = 0; i < MIPS; ++i) {
            auto &fp = footprint[i];
            for (UINT y = 0; y < (TX >> i); ++y)
                in.read(static_cast<char *>(p) + fp.Offset + fp.Footprint.RowPitch * y, 4 * (TX >> i));
        }
        staging->Unmap(0, nullptr);
        for (UINT i = 0; i < MIPS; ++i) {
            D3D12_TEXTURE_COPY_LOCATION src{}, dst{};
            src.pResource = staging.Get();
            src.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            src.PlacedFootprint = footprint[i];
            dst.pResource = texture.Get();
            dst.SubresourceIndex = i;
            list->CopyTextureRegion(&dst, 0, 0, 0, &src, nullptr);
        }
        transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        temp.push_back(staging);
        device->CreateShaderResourceView(texture.Get(), nullptr,
                                         view->GetCPUDescriptorHandleForHeapStart());
        submit();
        temp.clear();
    }
    void build() {
        D3D12_ROOT_PARAMETER bind[4]{};
        bind[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
        bind[0].Constants = {0, 0, sizeof(Data) / 4};
        bind[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_VERTEX;
        for (UINT i = 1; i < 3; ++i) {
            bind[i].ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV;
            bind[i].Descriptor = {i - 1, 0};
            bind[i].ShaderVisibility = D3D12_SHADER_VISIBILITY_VERTEX;
        }
        D3D12_DESCRIPTOR_RANGE range{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 2, 0, 0};
        bind[3].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        bind[3].DescriptorTable = {1, &range};
        bind[3].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        D3D12_STATIC_SAMPLER_DESC filter{};
        filter.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
        filter.AddressU = filter.AddressV = filter.AddressW = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
        filter.MaxLOD = float(MIPS - 1);
        filter.MaxAnisotropy = 1;
        filter.ComparisonFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        filter.ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        D3D12_ROOT_SIGNATURE_DESC desc{4, bind, 1, &filter,
                                       D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT};
        Blob binary, error;
        check(D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &binary, &error));
        check(device->CreateRootSignature(0, binary->GetBufferPointer(), binary->GetBufferSize(),
                                          IID_PPV_ARGS(&signature)));
        D3D12_INPUT_ELEMENT_DESC fields[] = {{"POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0,
                                              D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
                                             {"NORMAL", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 12,
                                              D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
                                             {"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 24,
                                              D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
                                             {"TANGENT", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 32,
                                              D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0}};
        auto compile = [&](UINT mode, const char *entry, const char *target) {
            std::string key = std::to_string(mode);
            D3D_SHADER_MACRO defines[] = {
                {"MODE", key.c_str()}, {"CEDAR", h.kind == Broadleaf ? "0" : "1"},
                {"TIP", h.kind == CedarTip ? "1" : "0"}, {nullptr, nullptr}};
            Blob shader, log;
            auto hr = D3DCompileFromFile(L"branchlets.hlsl", defines, nullptr, entry, target,
                                         D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS,
                                         0, &shader, &log);
            if (log)
                std::cerr << static_cast<const char *>(log->GetBufferPointer()) << "\n";
            check(hr);
            return shader;
        };
        auto pixel = compile(0, "ps", "ps_5_1");
        for (UINT mode = 0; mode < 4; ++mode) {
            auto vertex = compile(mode, "vs", "vs_5_1");
            D3D12_GRAPHICS_PIPELINE_STATE_DESC pso{};
            pso.pRootSignature = signature.Get();
            pso.VS = {vertex->GetBufferPointer(), vertex->GetBufferSize()};
            pso.PS = {pixel->GetBufferPointer(), pixel->GetBufferSize()};
            if (mode < 2)
                pso.InputLayout = {fields, 4};
            pso.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
            pso.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
            pso.SampleMask = UINT_MAX;
            pso.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
            pso.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
            pso.RasterizerState.FrontCounterClockwise = TRUE;
            pso.RasterizerState.DepthClipEnable = TRUE;
            pso.DepthStencilState.DepthEnable = TRUE;
            pso.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
            pso.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
            pso.NumRenderTargets = 1;
            pso.RTVFormats[0] = COLOR;
            pso.DSVFormat = DEPTH;
            pso.SampleDesc.Count = 1;
            check(device->CreateGraphicsPipelineState(&pso, IID_PPV_ARGS(&programs[mode])));
        }
    }
    void draw(UINT mode, float angle, float distance, bool save) {
        float clear[4]{};
        list->ClearRenderTargetView(rtv, clear, 0, nullptr);
        list->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, nullptr);
        list->EndQuery(times.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 2 * mode);
        list->SetPipelineState(programs[mode].Get());
        list->SetGraphicsRootShaderResourceView(2, (mode == 3 ? dense : params)->GetGPUVirtualAddress());
        Data data{0, 0, h.height, angle, distance};
        D3D12_VERTEX_BUFFER_VIEW vb{reference->GetGPUVirtualAddress(), h.leaves * stride, 48};
        if (mode == 0)
            list->IASetVertexBuffers(0, 1, &vb);
        if (mode >= 2)
            list->IASetVertexBuffers(0, 1, nullptr);
        if (mode == 0 || mode == 3) {
            list->SetGraphicsRoot32BitConstants(0, 5, &data, 0);
            list->DrawIndexedInstanced(h.leaves * h.indices, 1, 0, 0, 0);
        } else {
            for (auto &f : forms) {
                if (mode == 1) {
                    vb.BufferLocation = local->GetGPUVirtualAddress() + f.first * stride;
                    vb.SizeInBytes = f.size * stride;
                    list->IASetVertexBuffers(0, 1, &vb);
                }
                data.first = f.start;
                data.offset = f.first;
                list->SetGraphicsRoot32BitConstants(0, 5, &data, 0);
                list->DrawIndexedInstanced(f.size * h.indices, f.count, 0, 0, 0);
            }
        }
        list->EndQuery(times.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 2 * mode + 1);
        if (save) {
            transition(render, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
            D3D12_TEXTURE_COPY_LOCATION src{}, dst{};
            src.pResource = render.Get();
            dst.pResource = capture.Get();
            dst.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            dst.PlacedFootprint = {IMAGE * mode, {COLOR, W, H, 1, W * 4}};
            list->CopyTextureRegion(&dst, 0, 0, 0, &src, nullptr);
            transition(render, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        }
    }
    void run(UINT count, std::ofstream &pixels) {
        // Each path occupies every ordinal position equally often.
        constexpr UINT order[4][4] = {{0, 1, 3, 2}, {1, 2, 0, 3}, {2, 3, 1, 0}, {3, 0, 2, 1}};
        const D3D12_VIEWPORT viewport{0, 0, float(W), float(H), 0, 1};
        const D3D12_RECT rect{0, 0, W, H};
        ID3D12DescriptorHeap *heaps[] = {view.Get()};
        const D3D12_INDEX_BUFFER_VIEW ib{index->GetGPUVirtualAddress(), h.leaves * h.indices * 4,
                                         DXGI_FORMAT_R32_UINT};
        std::cout << "distance,sample,mesh,instances,gpu_instances,gpu\n";
        for (float d : {1.50f, 0.61f}) {
            for (int i = -32; i < int(count); ++i) {
                list->SetGraphicsRootSignature(signature.Get());
                list->SetDescriptorHeaps(1, heaps);
                list->SetGraphicsRootDescriptorTable(3, view->GetGPUDescriptorHandleForHeapStart());
                list->SetGraphicsRootShaderResourceView(1, frames->GetGPUVirtualAddress());
                list->IASetIndexBuffer(&ib);
                list->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                list->RSSetViewports(1, &viewport);
                list->RSSetScissorRects(1, &rect);
                list->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
                for (UINT m : order[(i + 32) % 4])
                    draw(m, -.46f + .0025f * i, d, i == -1);
                list->ResolveQueryData(times.Get(), D3D12_QUERY_TYPE_TIMESTAMP, 0, 8, results.Get(), 0);
                submit();
                D3D12_RANGE none{0, 0};
                void *data;
                if (i == -1) {
                    check(capture->Map(0, nullptr, &data));
                    pixels.write(static_cast<char *>(data), IMAGE * 4);
                    capture->Unmap(0, &none);
                }
                if (i < 0)
                    continue;
                check(results->Map(0, nullptr, &data));
                auto *t = static_cast<UINT64 *>(data);
                std::cout << std::fixed << std::setprecision(6) << d << "," << i;
                for (int k = 0; k < 4; ++k)
                    std::cout << "," << (t[2 * k + 1] - t[2 * k]) * 1000. / frequency;
                std::cout << "\n";
                results->Unmap(0, &none);
            }
        }
    }
};
int wmain(int argc, wchar_t **argv) {
    try {
        if (argc < 3)
            throw std::runtime_error("branchlets input.bin output.rgba [validate]");
        std::ifstream in;
        in.exceptions(std::ios::badbit | std::ios::failbit);
        in.open(argv[1], std::ios::binary);
        std::ofstream out;
        out.exceptions(std::ios::badbit | std::ios::failbit);
        out.open(argv[2], std::ios::binary);
        Study study;
        study.open(argc > 3);
        study.target();
        study.load(in);
        study.build();
        study.run(argc > 3 ? 4 : 240, out);
        if (argc > 3) {
            ComPtr<ID3D12InfoQueue> info;
            check(study.device.As(&info));
            bool failed = false;
            for (UINT64 i = 0; i < info->GetNumStoredMessages(); ++i) {
                SIZE_T size = 0;
                check(info->GetMessage(i, nullptr, &size));
                vector<unsigned char> data(size);
                auto *message = reinterpret_cast<D3D12_MESSAGE *>(data.data());
                check(info->GetMessage(i, message, &size));
                if (message->Severity <= D3D12_MESSAGE_SEVERITY_WARNING) {
                    std::cerr << message->pDescription << "\n";
                    failed = true;
                }
            }
            if (failed)
                throw std::runtime_error("D3D12 validation messages");
        }
    } catch (const std::exception &e) {
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
