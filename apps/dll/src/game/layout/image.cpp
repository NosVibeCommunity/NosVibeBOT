#include "game/layout/image.hpp"

#include <windows.h>

#include <algorithm>
#include <cstring>
#include <fstream>
#include <iterator>
#include <stdexcept>

namespace nosvibebot::game::layout {
namespace {

constexpr std::size_t kMaxSectionBytes = 64 * 1024 * 1024;

bool is_executable(const IMAGE_SECTION_HEADER& header) {
    return (header.Characteristics & IMAGE_SCN_MEM_EXECUTE) != 0;
}

}  // namespace

Image Image::of_current_process() {
    const auto base = reinterpret_cast<Address>(GetModuleHandleW(nullptr));
    const auto* dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    const auto* nt = reinterpret_cast<const IMAGE_NT_HEADERS*>(base + dos->e_lfanew);
    const auto* header = IMAGE_FIRST_SECTION(nt);

    Image image;
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i, ++header) {
        const std::size_t size = header->Misc.VirtualSize;
        if (size == 0 || size > kMaxSectionBytes) continue;

        Section section{base + header->VirtualAddress, is_executable(*header), std::vector<std::uint8_t>(size)};
        // Copied through the kernel: a section may contain pages that cannot be read.
        SIZE_T copied = 0;
        if (ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<LPCVOID>(section.address), section.bytes.data(),
                              size, &copied) &&
            copied == size) {
            image.sections_.push_back(std::move(section));
        }
    }
    return image;
}

Image Image::from_file(const std::filesystem::path& path) {
    std::ifstream stream(path, std::ios::binary);
    const std::vector<char> file{std::istreambuf_iterator<char>(stream), std::istreambuf_iterator<char>()};
    if (!stream && file.empty()) throw std::runtime_error("cannot read the file");

    // Copies `size` bytes at `offset` out of the file, or throws if they are not there.
    const auto read = [&file](std::size_t offset, void* target, std::size_t size) {
        if (offset > file.size() || size > file.size() - offset) throw std::runtime_error("not a valid executable");
        std::memcpy(target, file.data() + offset, size);
    };

    IMAGE_DOS_HEADER dos{};
    read(0, &dos, sizeof(dos));
    IMAGE_NT_HEADERS32 nt{};
    read(static_cast<std::size_t>(dos.e_lfanew), &nt, sizeof(nt));
    if (dos.e_magic != IMAGE_DOS_SIGNATURE || nt.Signature != IMAGE_NT_SIGNATURE ||
        nt.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR32_MAGIC) {
        throw std::runtime_error("not a 32-bit Windows executable");
    }

    Image image;
    const std::size_t first_section =
        static_cast<std::size_t>(dos.e_lfanew) + offsetof(IMAGE_NT_HEADERS32, OptionalHeader) + nt.FileHeader.SizeOfOptionalHeader;
    for (unsigned i = 0; i < nt.FileHeader.NumberOfSections; ++i) {
        IMAGE_SECTION_HEADER header{};
        read(first_section + i * sizeof(header), &header, sizeof(header));
        const std::size_t size = header.Misc.VirtualSize;
        if (size == 0 || size > kMaxSectionBytes) continue;

        // In memory a section is its file contents followed by zeroes.
        Section section{nt.OptionalHeader.ImageBase + header.VirtualAddress, is_executable(header),
                        std::vector<std::uint8_t>(size)};
        read(header.PointerToRawData, section.bytes.data(), std::min<std::size_t>(size, header.SizeOfRawData));
        image.sections_.push_back(std::move(section));
    }
    return image;
}

bool Image::contains(Address address) const {
    return std::any_of(sections_.begin(), sections_.end(), [address](const Section& section) {
        return address >= section.address && address - section.address < section.bytes.size();
    });
}

std::optional<std::uint32_t> Image::read_u32(Address address) const {
    for (const auto& section : sections_) {
        if (address < section.address) continue;
        const std::size_t offset = address - section.address;
        if (offset > section.bytes.size() || section.bytes.size() - offset < sizeof(std::uint32_t)) continue;
        std::uint32_t value = 0;
        std::memcpy(&value, section.bytes.data() + offset, sizeof(value));
        return value;
    }
    return std::nullopt;
}

}  // namespace nosvibebot::game::layout
