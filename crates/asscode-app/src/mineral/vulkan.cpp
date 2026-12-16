// Offscreen Vulkan for GTK, following scripts/verify-gpu/batch.cpp. Owned by
// one worker. No swapchain, desktop capture, or access to GTK's VkDevice.
#include <vulkan/vulkan.hpp>
#include <array>
#include <cstdio>
#include <cstring>
#include <optional>
#include <vector>

namespace {
constexpr auto format = vk::Format::eR8G8B8A8Unorm;
constexpr auto fragment = vk::ShaderStageFlagBits::eFragment;
constexpr auto sampled = vk::DescriptorType::eCombinedImageSampler;
constexpr auto storage = vk::DescriptorType::eStorageBuffer;
constexpr auto color = vk::ImageLayout::eColorAttachmentOptimal;
constexpr auto readOnly = vk::ImageLayout::eShaderReadOnlyOptimal;
constexpr auto transfer = vk::ImageLayout::eTransferSrcOptimal;
constexpr vk::ImageSubresourceRange range(vk::ImageAspectFlagBits::eColor, 0, 1, 0, 1);
constexpr unsigned arcadeBytes = 160 * 90 * 4;
constexpr unsigned pushBytes = 16 * sizeof(float);

struct Code {
    const uint8_t *bytes;
    size_t length;
};

struct Image {
    vk::UniqueDeviceMemory memory;
    vk::UniqueImage image;
    vk::UniqueImageView view;
};

struct Buffer {
    vk::UniqueDeviceMemory memory;
    vk::UniqueBuffer buffer;
};

struct Target {
    vk::Extent2D size;
    Image pane;
    Buffer readback;
};

struct Renderer {
    vk::UniqueInstance instance;
    vk::PhysicalDevice gpu;
    vk::UniqueDevice device;
    vk::Queue queue;
    vk::UniqueCommandPool commands;
    vk::CommandBuffer cmd;
    vk::UniqueDescriptorSetLayout bindings;
    vk::UniquePipelineLayout layout;
    vk::UniqueSampler sampler;
    Image scene;
    Buffer arcade;
    vk::UniqueDescriptorPool descriptors;
    vk::DescriptorSet set;
    vk::UniqueShaderModule vertex, material;
    vk::UniquePipeline background;
    std::array<vk::UniquePipeline, 16> materials;
    std::optional<Target> target;
    const vk::Extent2D sceneSize{600, 380};

    vk::UniqueDeviceMemory allocate(vk::MemoryRequirements req, vk::MemoryPropertyFlags flags,
                                    vk::MemoryPropertyFlags prefer = {}) {
        auto props = gpu.getMemoryProperties();
        for (auto wanted : {flags | prefer, flags}) {
            for (uint32_t i = 0; i < props.memoryTypeCount; ++i) {
                if ((req.memoryTypeBits & (1u << i)) && (props.memoryTypes[i].propertyFlags & wanted) == wanted)
                    return device->allocateMemoryUnique({req.size, i});
            }
        }
        throw std::runtime_error("no suitable Vulkan memory type");
    }

    Buffer buffer(size_t size, vk::BufferUsageFlags usage) {
        using M = vk::MemoryPropertyFlagBits;
        Buffer b;
        b.buffer = device->createBufferUnique({{}, size, usage});
        b.memory = allocate(device->getBufferMemoryRequirements(*b.buffer), M::eHostVisible | M::eHostCoherent,
                            M::eHostCached);
        device->bindBufferMemory(*b.buffer, *b.memory, 0);
        return b;
    }

    Image image(vk::Extent2D size, vk::ImageUsageFlags usage) {
        Image i;
        i.image = device->createImageUnique({{}, vk::ImageType::e2D, format, {size.width, size.height, 1},
            1, 1, vk::SampleCountFlagBits::e1, vk::ImageTiling::eOptimal, usage | vk::ImageUsageFlagBits::eColorAttachment});
        i.memory = allocate(device->getImageMemoryRequirements(*i.image), vk::MemoryPropertyFlagBits::eDeviceLocal);
        device->bindImageMemory(*i.image, *i.memory, 0);
        i.view = device->createImageViewUnique({{}, *i.image, vk::ImageViewType::e2D, format, {}, range});
        return i;
    }

    vk::UniqueShaderModule module(Code code) {
        // include_bytes! does not promise uint32_t alignment.
        if (!code.length || code.length % 4) throw std::runtime_error("invalid SPIR-V length");
        std::vector<uint32_t> words(code.length / 4);
        std::memcpy(words.data(), code.bytes, code.length);
        return device->createShaderModuleUnique({{}, code.length, words.data()});
    }

    vk::UniquePipeline pipeline(vk::ShaderModule shader, int model = -1) {
        vk::SpecializationMapEntry entry(0, 0, sizeof(model));
        vk::SpecializationInfo spec(1, &entry, sizeof(model), &model);
        vk::PipelineShaderStageCreateInfo stages[] = {
            {{}, vk::ShaderStageFlagBits::eVertex, *vertex, "main"},
            {{}, fragment, shader, "main", model < 0 ? nullptr : &spec}
        };
        vk::PipelineVertexInputStateCreateInfo input;
        vk::PipelineInputAssemblyStateCreateInfo assembly({}, vk::PrimitiveTopology::eTriangleList);
        vk::PipelineViewportStateCreateInfo viewport({}, 1, nullptr, 1, nullptr);
        vk::PipelineRasterizationStateCreateInfo raster;
        raster.setLineWidth(1.f);
        vk::PipelineMultisampleStateCreateInfo samples;
        vk::PipelineColorBlendAttachmentState write;
        write.setColorWriteMask(vk::ColorComponentFlagBits::eR | vk::ColorComponentFlagBits::eG |
                                vk::ColorComponentFlagBits::eB | vk::ColorComponentFlagBits::eA);
        vk::PipelineColorBlendStateCreateInfo blend({}, false, vk::LogicOp::eCopy, 1, &write);
        const vk::DynamicState states[] = {vk::DynamicState::eViewport, vk::DynamicState::eScissor};
        vk::PipelineDynamicStateCreateInfo dynamic({}, 2, states);
        vk::PipelineRenderingCreateInfo rendering(0, 1, &format);
        vk::GraphicsPipelineCreateInfo info({}, 2, stages, &input, &assembly, nullptr, &viewport, &raster,
                                             &samples, nullptr, &blend, &dynamic, *layout);
        info.pNext = &rendering;
        return device->createGraphicsPipelineUnique({}, info).value;
    }

    Renderer(Code vert, Code art, Code pane) {
        vk::ApplicationInfo app("AssCode Mineral Glass", 1, nullptr, 0, VK_API_VERSION_1_3);
        instance = vk::createInstanceUnique({{}, &app});
        uint32_t family = 0;
        for (auto candidate : instance->enumeratePhysicalDevices()) {
            auto props = candidate.getProperties();
            auto type = props.deviceType;
            if (type != vk::PhysicalDeviceType::eDiscreteGpu && type != vk::PhysicalDeviceType::eIntegratedGpu)
                continue;
            if (props.apiVersion < VK_API_VERSION_1_3) continue;
            auto features = candidate.getFeatures2<vk::PhysicalDeviceFeatures2, vk::PhysicalDeviceDynamicRenderingFeatures>();
            if (!features.get<vk::PhysicalDeviceDynamicRenderingFeatures>().dynamicRendering) continue;
            auto families = candidate.getQueueFamilyProperties();
            for (uint32_t i = 0; i < families.size(); ++i) {
                if (families[i].queueFlags & vk::QueueFlagBits::eGraphics) {
                    gpu = candidate;
                    family = i;
                    break;
                }
            }
            if (gpu && gpu.getProperties().deviceType == vk::PhysicalDeviceType::eDiscreteGpu) break;
        }
        if (!gpu) throw std::runtime_error("no hardware Vulkan 1.3 device with dynamic rendering");
        const float priority = .25f;
        vk::DeviceQueueCreateInfo queueInfo({}, family, 1, &priority);
        vk::PhysicalDeviceDynamicRenderingFeatures rendering(true);
        vk::DeviceCreateInfo info({}, 1, &queueInfo);
        info.pNext = &rendering;
        device = gpu.createDeviceUnique(info);
        queue = device->getQueue(family, 0);
        commands = device->createCommandPoolUnique({vk::CommandPoolCreateFlagBits::eTransient, family});
        cmd = device->allocateCommandBuffers({*commands, vk::CommandBufferLevel::ePrimary, 1}).at(0);
        vk::DescriptorSetLayoutBinding slots[] = {{0, sampled, 1, fragment}, {1, storage, 1, fragment}};
        bindings = device->createDescriptorSetLayoutUnique({{}, 2, slots});
        vk::PushConstantRange push(fragment, 0, pushBytes);
        layout = device->createPipelineLayoutUnique({{}, 1, &*bindings, 1, &push});
        vk::SamplerCreateInfo filtering({}, vk::Filter::eLinear, vk::Filter::eLinear);
        filtering.addressModeU = filtering.addressModeV = filtering.addressModeW = vk::SamplerAddressMode::eClampToEdge;
        sampler = device->createSamplerUnique(filtering);
        scene = image(sceneSize, vk::ImageUsageFlagBits::eSampled);
        arcade = buffer(arcadeBytes, vk::BufferUsageFlagBits::eStorageBuffer);
        vk::DescriptorPoolSize sizes[] = {{sampled, 1}, {storage, 1}};
        descriptors = device->createDescriptorPoolUnique({{}, 1, 2, sizes});
        set = device->allocateDescriptorSets({*descriptors, 1, &*bindings}).at(0);
        vk::DescriptorImageInfo texture(*sampler, *scene.view, readOnly);
        vk::DescriptorBufferInfo frame(*arcade.buffer, 0, arcadeBytes);
        vk::WriteDescriptorSet writes[] = {{set, 0, 0, 1, sampled, &texture}, {set, 1, 0, 1, storage, nullptr, &frame}};
        device->updateDescriptorSets(writes, {});
        vertex = module(vert);
        material = module(pane);
        background = pipeline(*module(art));
    }

    void pass(const Image &output, vk::Extent2D size, vk::Pipeline program, bool first) {
        using S = vk::PipelineStageFlagBits;
        using A = vk::AccessFlagBits;
        vk::ImageMemoryBarrier barrier({}, A::eColorAttachmentWrite, vk::ImageLayout::eUndefined, color,
                                       VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED, *output.image, range);
        cmd.pipelineBarrier(S::eTopOfPipe, S::eColorAttachmentOutput, {}, {}, {}, barrier);
        vk::RenderingAttachmentInfo attachment;
        attachment.setImageView(*output.view).setImageLayout(color).setLoadOp(vk::AttachmentLoadOp::eDontCare)
                  .setStoreOp(vk::AttachmentStoreOp::eStore);
        vk::Rect2D area({0, 0}, size);
        cmd.beginRendering({{}, area, 1, 0, 1, &attachment});
        cmd.setViewport(0, vk::Viewport(0, 0, float(size.width), float(size.height), 0, 1));
        cmd.setScissor(0, area);
        cmd.bindPipeline(vk::PipelineBindPoint::eGraphics, program);
        if (!first) cmd.bindDescriptorSets(vk::PipelineBindPoint::eGraphics, *layout, 0, set, {});
        cmd.draw(3, 1, 0, 0);
        cmd.endRendering();
        barrier.setOldLayout(color).setNewLayout(first ? readOnly : transfer).setSrcAccessMask(A::eColorAttachmentWrite)
               .setDstAccessMask(first ? A::eShaderRead : A::eTransferRead);
        cmd.pipelineBarrier(S::eColorAttachmentOutput, first ? S::eFragmentShader : S::eTransfer, {}, {}, {}, barrier);
    }

    void draw(uint32_t model, vk::Extent2D size, const float *frame, const uint8_t *game, uint8_t *out) {
        const size_t bytes = size_t(size.width) * size.height * 4;
        auto &program = materials.at(model);
        if (!program) program = pipeline(*material, int(model));
        if (!target || target->size != size) {
            target.emplace(Target{size, image(size, vk::ImageUsageFlagBits::eTransferSrc),
                                  buffer(bytes, vk::BufferUsageFlagBits::eTransferDst)});
        }
        if (game) {
            std::memcpy(device->mapMemory(*arcade.memory, 0, arcadeBytes), game, arcadeBytes);
            device->unmapMemory(*arcade.memory);
        }
        device->resetCommandPool(*commands);
        cmd.begin({vk::CommandBufferUsageFlagBits::eOneTimeSubmit});
        cmd.pushConstants(*layout, fragment, 0, pushBytes, frame);
        pass(scene, sceneSize, *background, true);
        pass(target->pane, size, *program, false);
        vk::BufferImageCopy copy(0, 0, 0, {vk::ImageAspectFlagBits::eColor, 0, 0, 1}, {}, {size.width, size.height, 1});
        cmd.copyImageToBuffer(*target->pane.image, transfer, *target->readback.buffer, copy);
        vk::MemoryBarrier done(vk::AccessFlagBits::eTransferWrite, vk::AccessFlagBits::eHostRead);
        cmd.pipelineBarrier(vk::PipelineStageFlagBits::eTransfer, vk::PipelineStageFlagBits::eHost, {}, done, {}, {});
        cmd.end();
        vk::SubmitInfo submit;
        submit.setCommandBuffers(cmd);
        queue.submit(submit);
        queue.waitIdle(); // Private queue; only one frame can be in flight.
        auto memory = *target->readback.memory;
        std::memcpy(out, device->mapMemory(memory, 0, bytes), bytes);
        device->unmapMemory(memory);
    }
};
} // namespace

// All data is borrowed only for the duration of a call. Exceptions never cross into Rust.
extern "C" Renderer *mineral_create(Code vert, Code art, Code pane, char *error) noexcept try {
    return new Renderer(vert, art, pane);
} catch (const std::exception &e) {
    std::snprintf(error, 256, "%s", e.what());
    return nullptr;
}

extern "C" bool mineral_draw(Renderer *renderer, uint32_t model, uint32_t width, uint32_t height,
                             const float *frame, const uint8_t *game, uint8_t *out, char *error) noexcept try {
    renderer->draw(model, {width, height}, frame, game, out);
    return true;
} catch (const std::exception &e) {
    std::snprintf(error, 256, "%s", e.what());
    return false;
}

extern "C" void mineral_destroy(Renderer *renderer) noexcept { delete renderer; }
