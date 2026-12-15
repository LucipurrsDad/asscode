// Optional Linux Vulkan runner for sha256.comp. Receives only a locally generated batch.
#include <vulkan/vulkan.hpp>
#include <chrono>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <vector>

using Words = std::vector<uint32_t>;
static Words read_words(const char *path) {
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    auto n = file.tellg();
    if (n <= 0 || n > 64*1024*1024 || n % 4) throw std::runtime_error("Invalid input size");
    Words result(n / 4);
    file.seekg(0);
    if (!file.read(reinterpret_cast<char *>(result.data()), n)) throw std::runtime_error("Short read");
    return result;
}

int main(int argc, char **argv) try {
    if (argc != 3) throw std::runtime_error("Expected shader and padded batch");
    auto code = read_words(argv[1]);
    auto data = read_words(argv[2]);
    uint32_t count = data[0];
    if (!count || count > 8192 || 1 + 10*count > data.size()) throw std::runtime_error("Bad count");
    for (uint32_t i = 0; i < count; i++) {
        auto start = data[1+10*i], end = data[2+10*i];
        if (start < 1+10*count || end > data.size() || end <= start || (end-start)%16 || end-start > 524288)
            throw std::runtime_error("Bad block range");
    }
    auto instance = vk::createInstanceUnique(vk::InstanceCreateInfo{});
    vk::PhysicalDevice gpu;
    uint32_t family = 0;
    for (auto candidate : instance->enumeratePhysicalDevices()) {
        auto type = candidate.getProperties().deviceType;
        if (type != vk::PhysicalDeviceType::eDiscreteGpu && type != vk::PhysicalDeviceType::eIntegratedGpu) continue;
        auto families = candidate.getQueueFamilyProperties();
        for (uint32_t i=0; i<families.size(); i++) {
            if (families[i].queueFlags & vk::QueueFlagBits::eCompute) {
                gpu = candidate;
                family = i;
                break;
            }
        }
        if (gpu && type == vk::PhysicalDeviceType::eDiscreteGpu) break;
    }
    if (!gpu) throw std::runtime_error("No hardware Vulkan compute device");
    std::cerr << "Vulkan device: " << gpu.getProperties().deviceName.data() << '\n';
    const float priority = 0.5f;
    vk::DeviceQueueCreateInfo qinfo({}, family, 1, &priority);
    auto device = gpu.createDeviceUnique(vk::DeviceCreateInfo({}, 1, &qinfo));
    auto queue = device->getQueue(family, 0);
    const size_t bytes = data.size()*4;
    if (bytes > gpu.getProperties().limits.maxStorageBufferRange) throw std::runtime_error("Batch too big");
    vk::UniqueDeviceMemory memory;
    auto buffer = device->createBufferUnique({{}, bytes, vk::BufferUsageFlagBits::eStorageBuffer});
    auto req = device->getBufferMemoryRequirements(*buffer);
    auto props = gpu.getMemoryProperties();
    auto flags = vk::MemoryPropertyFlagBits::eHostVisible | vk::MemoryPropertyFlagBits::eHostCoherent;
    for (uint32_t i=0; i<props.memoryTypeCount; i++) {
        if ((req.memoryTypeBits & (1u<<i)) && (props.memoryTypes[i].propertyFlags & flags) == flags) {
            memory = device->allocateMemoryUnique({req.size, i});
            break;
        }
    }
    if (!memory) throw std::runtime_error("No coherent host-visible memory");
    device->bindBufferMemory(*buffer, *memory, 0);
    auto mapped = device->mapMemory(*memory, 0, bytes);
    std::memcpy(mapped, data.data(), bytes);
    device->unmapMemory(*memory);

    const auto storage = vk::DescriptorType::eStorageBuffer;
    vk::DescriptorSetLayoutBinding binding(0, storage, 1, vk::ShaderStageFlagBits::eCompute);
    auto setLayout = device->createDescriptorSetLayoutUnique({{}, 1, &binding});
    auto layout = device->createPipelineLayoutUnique({{}, 1, &*setLayout});
    vk::DescriptorPoolSize poolSize(storage, 1);
    auto pool = device->createDescriptorPoolUnique({{}, 1, 1, &poolSize});
    auto set = device->allocateDescriptorSets({*pool, 1, &*setLayout}).at(0);
    vk::DescriptorBufferInfo info(*buffer, 0, bytes);
    vk::WriteDescriptorSet update(set, 0, 0, 1, storage, nullptr, &info);
    device->updateDescriptorSets(update, {});
    auto shader = device->createShaderModuleUnique({{}, code.size()*4, code.data()});
    vk::PipelineShaderStageCreateInfo stage({}, vk::ShaderStageFlagBits::eCompute, *shader, "main");
    auto pipeline = device->createComputePipelineUnique({}, {{}, stage, *layout}).value;
    auto cmdPool = device->createCommandPoolUnique({{}, family});
    auto cmd = device->allocateCommandBuffers({*cmdPool, vk::CommandBufferLevel::ePrimary, 1}).at(0);
    cmd.begin(vk::CommandBufferBeginInfo{});
    cmd.bindPipeline(vk::PipelineBindPoint::eCompute, *pipeline);
    cmd.bindDescriptorSets(vk::PipelineBindPoint::eCompute, *layout, 0, set, {});
    cmd.dispatch((count+63)/64, 1, 1);
    vk::MemoryBarrier barrier(vk::AccessFlagBits::eShaderWrite, vk::AccessFlagBits::eHostRead);
    cmd.pipelineBarrier(vk::PipelineStageFlagBits::eComputeShader, vk::PipelineStageFlagBits::eHost, {}, barrier, {}, {});
    cmd.end();
    vk::SubmitInfo submit;
    submit.setCommandBuffers(cmd);
    auto start = std::chrono::steady_clock::now();
    queue.submit(submit);
    queue.waitIdle();
    auto elapsed = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now()-start);
    std::cerr << "Submit through queue idle: " << elapsed.count() << " ms\n";
    mapped = device->mapMemory(*memory, 0, bytes);
    std::memcpy(data.data(), mapped, bytes);
    device->unmapMemory(*memory);
    for (uint32_t i=0; i<count; i++) {
        std::cout.write(reinterpret_cast<char *>(&data[3+10*i]), 32);
    }
    return std::cout ? 0 : 1;
} catch (const std::exception &err) {
    std::cerr << err.what() << '\n';
    return 1;
}
