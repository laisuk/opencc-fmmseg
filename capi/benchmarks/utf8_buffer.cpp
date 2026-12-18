#include "opencc_fmmseg_capi.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdlib>
#include <fstream>
#include <iostream>
#include <iterator>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

int main(int argc, char **argv) {
    if (argc != 2) {
        std::cerr << "Usage: utf8_buffer_bench <UTF-8 text file>\n";
        return 1;
    }
    std::ifstream file(argv[1], std::ios::binary);
    const std::string input((std::istreambuf_iterator<char>(file)), {});
    if (input.empty() || input.find('\0') != std::string::npos) {
        std::cerr << "The benchmark requires nonempty UTF-8 text without NUL bytes.\n";
        return 1;
    }

    const std::unique_ptr<void, decltype(&opencc_delete)> cc(opencc_new(), opencc_delete);
    if (!cc) return 1;
    constexpr auto cfg = OPENCC_CONFIG_S2T;
    const std::unique_ptr<char, decltype(&opencc_string_free)> reference(
        opencc_convert_cfg(cc.get(), input.c_str(), cfg, false), opencc_string_free);
    if (!reference) return 1;
    const std::string_view expected(reference.get());

    // Validate byte parity before timing. Each timed iteration includes release
    // of the result. The caller-buffer case allocates after its size query.
    const auto run = [&](std::size_t method, bool check) {
        if (method == 0) {
            char *output = opencc_convert_cfg(cc.get(), input.c_str(), cfg, false);
            if (!output || (check && expected != output)) std::abort();
            opencc_string_free(output);
        } else if (method == 1) {
            opencc_utf8_buffer_t output{};
            if (!opencc_convert_cfg_utf8(cc.get(), input.data(), input.size(), cfg,
                                         false, &output)) std::abort();
            if (check && expected != std::string_view(output.data, output.len)) std::abort();
            opencc_utf8_buffer_free(&output);
        } else {
            std::size_t required = 0;
            if (!opencc_convert_cfg_mem_len(cc.get(), input.data(), input.size(), cfg,
                                            false, nullptr, 0, &required)) std::abort();
            const std::unique_ptr<char[]> output(new char[required]);
            if (!opencc_convert_cfg_mem_len(cc.get(), input.data(), input.size(), cfg,
                                            false, output.get(), required, &required)) std::abort();
            if (check && expected != std::string_view(output.get(), required - 1)) std::abort();
        }
    };

    constexpr std::array names{"allocated C string", "owned UTF-8 buffer", "caller buffer (query + write)"};
    constexpr std::size_t rounds = 15;
    std::cout << input.size() << " input bytes, " << expected.size() << " output bytes\n";
    for (const bool parallel : {false, true}) {
        opencc_set_parallel(cc.get(), parallel);
        std::array<std::vector<double>, names.size()> times;
        for (std::size_t method = 0; method < names.size(); ++method) {
            run(method, true);
            run(method, false);
        }
        for (std::size_t round = 0; round < rounds; ++round) {
            for (std::size_t step = 0; step < names.size(); ++step) {
                const auto method = (round + step) % names.size();
                const auto start = std::chrono::steady_clock::now();
                run(method, false);
                const auto elapsed = std::chrono::steady_clock::now() - start;
                times[method].push_back(std::chrono::duration<double, std::milli>(elapsed).count());
            }
        }
        std::cout << "parallel=" << parallel << ", median of " << rounds << " runs\n";
        for (std::size_t method = 0; method < names.size(); ++method) {
            auto &samples = times[method];
            std::sort(samples.begin(), samples.end());
            std::cout << names[method] << ": " << samples[rounds / 2] << " ms\n";
        }
    }
}
