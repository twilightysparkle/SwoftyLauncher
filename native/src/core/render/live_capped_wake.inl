// Owns the onboard spray producer's GPU resources.
struct CappedWake {
    static constexpr UINT groups = 32, rays = 9, words = groups * (rays + 1) + 1;
    static constexpr UINT result_bytes = words * 4;
    ID3D12RootSignature *root = nullptr;
    ID3D12PipelineState *pipeline = nullptr;
    ID3D12PipelineState *reduce = nullptr;
    ID3D12DescriptorHeap *heap = nullptr;
    ID3D12Resource *atlas = nullptr, *empty_film = nullptr;
    struct Sample { ID3D12Resource *resource = nullptr; };
    static constexpr UINT film_offset = (result_bytes + 15) & ~15u, film_bytes = 32;
    static constexpr UINT target_offset = film_offset + 2 * sizeof(float);
    std::array<std::shared_ptr<Sample>, 12> pool;
    static bool buffer(ID3D12Device *device, ID3D12Resource **out, UINT64 bytes, D3D12_HEAP_TYPE type,
                       D3D12_RESOURCE_STATES initial, D3D12_RESOURCE_FLAGS flags = D3D12_RESOURCE_FLAG_NONE) {
        const D3D12_HEAP_PROPERTIES properties{type, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 1, 1};
        const D3D12_RESOURCE_DESC desc{D3D12_RESOURCE_DIMENSION_BUFFER, 0, bytes, 1, 1, 1, DXGI_FORMAT_UNKNOWN,
                                       {1, 0}, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, flags};
        return SUCCEEDED(device->CreateCommittedResource(&properties, D3D12_HEAP_FLAG_NONE, &desc, initial,
                                                          nullptr, IID_PPV_ARGS(out)));
    }

    bool initialize(ID3D12Device *device, const std::filesystem::path &directory, ID3D12Resource *game_atlas) {
        const D3D12_DESCRIPTOR_RANGE range{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 1, 0, 0};
        D3D12_ROOT_PARAMETER params[8]{};
        const UINT registers[] = {0, 2, 3, 4};
        for (UINT i = 0; i != 4; ++i) {
            params[i].ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV;
            params[i].Descriptor.ShaderRegister = registers[i];
        }
        params[4].ParameterType = D3D12_ROOT_PARAMETER_TYPE_UAV;
        params[4].Descriptor.ShaderRegister = 1;
        params[5].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
        params[5].Constants = {0, 0, 16};
        params[6].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        params[6].DescriptorTable = {1, &range};
        params[7].ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV;
        params[7].Descriptor.ShaderRegister = 5;
        D3D12_STATIC_SAMPLER_DESC sampler{};
        sampler.Filter = D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT;
        sampler.AddressU = sampler.AddressV = sampler.AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
        sampler.MaxAnisotropy = 1;
        sampler.ComparisonFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        sampler.MaxLOD = D3D12_FLOAT32_MAX;
        const D3D12_ROOT_SIGNATURE_DESC desc{8, params, 1, &sampler, D3D12_ROOT_SIGNATURE_FLAG_NONE};
        const auto serialize = reinterpret_cast<decltype(&D3D12SerializeRootSignature)>(
            GetProcAddress(GetModuleHandleW(L"d3d12.dll"), "D3D12SerializeRootSignature"));
        ID3DBlob *binary = nullptr;
        if (!serialize || FAILED(serialize(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &binary, nullptr))) return false;
        const auto status = device->CreateRootSignature(0, binary->GetBufferPointer(), binary->GetBufferSize(), IID_PPV_ARGS(&root));
        binary->Release();
        if (FAILED(status)) return false;

        std::ifstream code(directory / L"live.dxil", std::ios::binary);
        std::vector<char> shader{std::istreambuf_iterator<char>(code), {}};
        if (shader.empty()) return false;
        D3D12_COMPUTE_PIPELINE_STATE_DESC compute{};
        compute.pRootSignature = root;
        compute.CS = {shader.data(), shader.size()};
        if (FAILED(device->CreateComputePipelineState(&compute, IID_PPV_ARGS(&pipeline)))) return false;
        std::ifstream reduction(directory / L"reduce.dxil", std::ios::binary);
        std::vector<char> reduction_code{std::istreambuf_iterator<char>(reduction), {}};
        if (reduction_code.empty()) return false;
        compute.CS = {reduction_code.data(), reduction_code.size()};
        if (FAILED(device->CreateComputePipelineState(&compute, IID_PPV_ARGS(&reduce)))) return false;
        if (!buffer(device, &empty_film, film_bytes, D3D12_HEAP_TYPE_UPLOAD,
                    D3D12_RESOURCE_STATE_GENERIC_READ)) return false;
        void *mapped = nullptr;
        const D3D12_RANGE no_read{0, 0};
        if (FAILED(empty_film->Map(0, &no_read, &mapped))) return false;
        std::memset(mapped, 0, film_bytes);
        const D3D12_RANGE written{0, film_bytes};
        empty_film->Unmap(0, &written);
        for (auto &slot : pool) {
            slot = std::make_shared<Sample>();
            if (!buffer(device, &slot->resource, film_offset + film_bytes, D3D12_HEAP_TYPE_DEFAULT,
                        D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)) return false;
        }
        atlas = game_atlas;
        atlas->AddRef();
        const D3D12_DESCRIPTOR_HEAP_DESC descriptors{D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 1,
                                                     D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, 0};
        if (FAILED(device->CreateDescriptorHeap(&descriptors, IID_PPV_ARGS(&heap)))) return false;
        D3D12_SHADER_RESOURCE_VIEW_DESC srv{};
        srv.Format = DXGI_FORMAT_BC5_UNORM;
        srv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
        srv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        srv.Texture2DArray.MipLevels = 1;
        srv.Texture2DArray.ArraySize = 64;
        device->CreateShaderResourceView(atlas, &srv, heap->GetCPUDescriptorHandleForHeapStart());
        return true;
    }

    static D3D12_RESOURCE_BARRIER transition(ID3D12Resource *resource, D3D12_RESOURCE_STATES before,
                                             D3D12_RESOURCE_STATES after) {
        D3D12_RESOURCE_BARRIER barrier{};
        barrier.Transition = {resource, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, before, after};
        return barrier;
    }

    void record(ID3D12GraphicsCommandList *list, const render::d3d12::ListState &saved,
                ID3D12Resource *const inputs[4], const std::array<float, 12> &view, ID3D12Resource *readback,
                ID3D12Resource *output, ID3D12Resource *previous, float seconds) {
        D3D12_RESOURCE_BARRIER moves[] = {
            transition(inputs[0], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            transition(inputs[1], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        };
        barrier_original(list, 2, moves);
        const auto writable = transition(output, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                                         D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        barrier_original(list, 1, &writable);
        list->SetPipelineState(pipeline);
        list->SetDescriptorHeaps(1, &heap);
        list->SetComputeRootSignature(root);
        for (UINT i = 0; i != 4; ++i) list->SetComputeRootShaderResourceView(i, inputs[i]->GetGPUVirtualAddress());
        list->SetComputeRootUnorderedAccessView(4, output->GetGPUVirtualAddress());
        float constants[16]{};
        for (UINT i = 0; i != 4; ++i) std::memcpy(constants + i * 4, view.data() + i * 3, 3 * sizeof(float));
        constants[3] = seconds;
        list->SetComputeRoot32BitConstants(5, 16, constants, 0);
        list->SetComputeRootDescriptorTable(6, heap->GetGPUDescriptorHandleForHeapStart());
        list->Dispatch(groups, 1, 1);
        for (auto &move : moves) std::swap(move.Transition.StateBefore, move.Transition.StateAfter);
        barrier_original(list, 2, moves);
        D3D12_RESOURCE_BARRIER ordered{};
        ordered.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
        ordered.UAV.pResource = output;
        barrier_original(list, 1, &ordered);
        list->SetPipelineState(reduce);
        list->SetComputeRootShaderResourceView(7, previous ? previous->GetGPUVirtualAddress() + film_offset
                                                         : empty_film->GetGPUVirtualAddress());
        list->Dispatch(1, 1, 1);
        const auto copy = transition(output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        barrier_original(list, 1, &copy);
        list->CopyBufferRegion(readback, 0, output, target_offset, sizeof(float));
        const auto readable = transition(output, D3D12_RESOURCE_STATE_COPY_SOURCE,
                                         D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        barrier_original(list, 1, &readable);
        render::d3d12::restore_list_state(list, saved);
    }
};
