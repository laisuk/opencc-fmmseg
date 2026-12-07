#pragma once

#include "opencc_fmmseg_capi.h"

#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// RAII convenience wrapper around the opencc-fmmseg C API.
/**
 * Move-only C++17 owner of a native OpenCC instance.
 *
 * Conversion and text transformations return output or error text as a
 * std::string. Calls that reach native conversion or transformation update
 * the calling thread's diagnostic, available through lastError(). Empty
 * string-view inputs return immediately and leave that diagnostic unchanged.
 *
 * Ordinary string-view conversion passes the full input byte range, including
 * embedded NULs. Config names retain C-string interpretation.
 *
 * Synchronize settings changes, moves, and destruction with calls that use
 * the same helper.
 */
class OpenccFmmsegHelper {
public:
    /**
     * One owned UTF-8 source-target mapping used during immutable
     * construction.
     *
     * Both strings must contain valid UTF-8 and must not contain embedded
     * NUL bytes.
     *
     * @since v0.11.5
     */
    struct CustomPair {
        /** Source dictionary key. */
        std::string source;

        /** Replacement dictionary value. */
        std::string target;
    };

    /**
     * One owned custom dictionary specification used during construction.
     *
     * The wrapper converts these C++ values to the temporary pointer arrays
     * required by the C API. The resulting native OpenCC instance copies all
     * dictionary data and remains immutable after construction.
     *
     * @since v0.11.5
     */
    struct CustomDictSpec {
        /** One of the `OPENCC_DICT_SLOT_*` constants. */
        opencc_dict_slot_t slot;

        /** `OPENCC_CUSTOM_DICT_APPEND` or `OPENCC_CUSTOM_DICT_OVERRIDE`. */
        opencc_custom_dict_mode_t mode;

        /** Source-target mappings to apply to the selected slot. */
        std::vector<CustomPair> pairs;
    };

    // Uses the embedded dictionaries and inherits the empty-dictionary
    // fallback and diagnostic from opencc_new().
    OpenccFmmsegHelper()
        : opencc_(opencc_new()) {
        if (!opencc_)
            throw std::runtime_error("Failed to initialize OpenCC instance.");
    }

    /**
     * Creates an OpenCC instance using the embedded dictionaries
     * plus the supplied in-memory custom dictionary specifications.
     *
     * The input strings and arrays are needed only during this constructor.
     * The native constructor copies all required data before returning.
     *
     * An empty specification vector uses the embedded dictionaries without
     * overlays. This constructor reports a dictionary load failure by throwing
     * std::runtime_error.
     *
     * @param specs
     *     Custom dictionary specifications applied during construction.
     *
     * @throws std::runtime_error
     *     If a slot, mode, pair, or UTF-8 string is invalid, or native
     *     construction otherwise fails.
     *
     * @since v0.11.5
     */
    explicit OpenccFmmsegHelper(const std::vector<CustomDictSpec> &specs)
        : opencc_(createCustomOpencc(specs)) {
    }

    OpenccFmmsegHelper(const OpenccFmmsegHelper &) = delete;

    OpenccFmmsegHelper &operator=(const OpenccFmmsegHelper &) = delete;

    OpenccFmmsegHelper(OpenccFmmsegHelper &&other) noexcept
        : opencc_(std::exchange(other.opencc_, nullptr)),
          configId_(other.configId_),
          punctuationEnabled_(other.punctuationEnabled_),
          configName_(std::move(other.configName_)),
          useConfigName_(other.useConfigName_) {
        other.useConfigName_ = false;
    }

    OpenccFmmsegHelper &operator=(OpenccFmmsegHelper &&other) noexcept {
        if (this != &other) {
            cleanup();
            opencc_ = std::exchange(other.opencc_, nullptr);
            configId_ = other.configId_;
            punctuationEnabled_ = other.punctuationEnabled_;
            configName_ = std::move(other.configName_);
            useConfigName_ = other.useConfigName_;
            other.useConfigName_ = false;
        }
        return *this;
    }

    ~OpenccFmmsegHelper() noexcept { cleanup(); }

    // Stores the active numeric config for the stateful overloads.
    // Invalid ids are preserved so the next conversion surfaces the native
    // `Invalid config: <id>` error instead of silently changing behavior.
    void setConfigId(const opencc_config_t configId) noexcept {
        configId_ = configId;
        configName_.clear();
        useConfigName_ = false;
    }

    [[nodiscard]] opencc_config_t getConfigId() const noexcept { return configId_; }

    // Stores the active config name for the stateful overloads.
    // The exact text is preserved so invalid names surface through the same
    // error message as the C API.
    void setConfig(const std::string_view cfgName) {
        configName_.assign(cfgName.data(), cfgName.size());
        useConfigName_ = true;

        opencc_config_t parsed = 0;
        configId_ = lookupConfigId(cfgName, parsed) ? parsed : 0;
    }

    // Stores the punctuation-conversion flag for the stateful overloads.
    void setPunctuation(const bool enable) noexcept { punctuationEnabled_ = enable; }
    [[nodiscard]] bool punctuationEnabled() const noexcept { return punctuationEnabled_; }

    // ---------------------------
    // Easy/default APIs
    // ---------------------------

    // Converts using an explicit numeric config.
    [[nodiscard]] std::string convert_cfg(const std::string_view input,
                                          const opencc_config_t configId,
                                          const bool punctuation = false) const {
        if (input.empty()) return {};
        return convertByCfg(input, configId, punctuation);
    }

    // Input must be NUL-terminated UTF-8 and remain alive for the entire call.
    // No intermediate input string is allocated or copied.
    // Null and empty input return an empty result without calling the C API.
    [[nodiscard]] std::string convert_cfg_cstr(const char *input,
                                               const opencc_config_t configId,
                                               const bool punctuation = false) const {
        if (!input || *input == '\0') return {};
        return convertByCfgCstr(input, configId, punctuation);
    }

    // Converts using the stored config source and punctuation flag.
    [[nodiscard]] std::string convert_cfg(const std::string_view input) const {
        if (input.empty()) return {};
        if (useConfigName_) {
            return convertByName(input, configName_, punctuationEnabled_);
        }
        return convertByCfg(input, configId_, punctuationEnabled_);
    }

    // Converts using an explicit config name.
    [[nodiscard]] std::string convert(const std::string_view input,
                                      const std::string_view configName,
                                      const bool punctuation = false) const {
        if (input.empty()) return {};
        return convertByName(input, configName, punctuation);
    }

    // Converts using the stored config/punctuation state.
    [[nodiscard]] std::string convert(const std::string_view input) const {
        return convert_cfg(input);
    }

    // ---------------------------
    // Legacy conversion aliases
    // ---------------------------

    // Compatibility alias retained for existing callers.
    // New code should use convert_cfg(); the native buffer implementation is an
    // internal detail because this wrapper returns an owning std::string.
    [[deprecated("Use convert_cfg() instead.")]]
    [[nodiscard]] std::string convert_cfg_mem_len(
        const std::string_view input,
        const opencc_config_t configId,
        const bool punctuation = false
    ) const {
        if (input.empty()) return {};
        return convertByCfgMemLen(input, configId, punctuation);
    }

    // Compatibility alias using the stored config/punctuation state.
    [[deprecated("Use convert_cfg() instead.")]]
    [[nodiscard]] std::string convert_cfg_mem_len(const std::string_view input) const {
        if (input.empty()) return {};
        if (useConfigName_) {
            opencc_config_t parsed = 0;
            if (!lookupConfigId(configName_, parsed)) {
                return invalidConfigMessage(configName_);
            }
            return convertByCfgMemLen(input, parsed, punctuationEnabled_);
        }
        return convertByCfgMemLen(input, configId_, punctuationEnabled_);
    }

    // Compatibility alias for the config-name conversion overload.
    [[deprecated("Use convert() instead.")]]
    [[nodiscard]] std::string convert_mem_len(
        const std::string_view input,
        const std::string_view configName,
        const bool punctuation = false
    ) const {
        if (input.empty()) return {};

        opencc_config_t parsed = 0;
        if (!lookupConfigId(configName, parsed)) {
            return invalidConfigMessage(configName);
        }

        return convertByCfgMemLen(input, parsed, punctuation);
    }

    // Checks whether the input appears simplified or traditional.
    // Returns the codes from opencc_zho_check(). Empty input returns 0
    // without calling the C API.
    [[nodiscard]] int zhoCheck(const std::string_view input) const {
        if (input.empty()) return 0;
        const std::string tmp(input);
        return opencc_zho_check(opencc_, tmp.c_str());
    }

    // Normalizes CJK Compatibility Ideographs.
    [[nodiscard]] std::string normalizeCompat(const std::string_view input) const {
        if (input.empty()) return {};
        return transformString(input, opencc_normalize_compat);
    }

    // Applies the extended compatibility normalization pipeline.
    [[nodiscard]] std::string normalizeCompatExtended(const std::string_view input) const {
        if (input.empty()) return {};
        return transformString(input, opencc_normalize_compat_extended);
    }

    /**
     * Applies the curated compatibility table. For example, 聼⽟神 becomes
     * 聽玉神. Use normalizeCompatExtended() to include the separate CJK
     * Compatibility Ideograph table.
     */
    [[nodiscard]] std::string normalizeUnicodeCompat(const std::string_view input) const {
        if (input.empty()) return {};
        return transformString(input, opencc_normalize_unicode_compat);
    }

    // Applies the built-in DeTofu display-compatibility fallback.
    [[nodiscard]] std::string detofu(
        const std::string_view input,
        const opencc_detofu_level_t level = OPENCC_DETOFU_EXT_B
    ) const {
        if (input.empty()) return {};

        const std::string in(input);
        return takeNativeString(opencc_detofu(opencc_, in.c_str(), level));
    }

    // Returns the calling thread's native last-error string. Call this on the
    // same thread immediately after a failed C API call. The C API returns an
    // independent allocation, which this helper releases with
    // `opencc_error_free()` after copying; no error produces "No error".
    [[nodiscard]] static std::string lastError() {
        const std::unique_ptr<char, decltype(&opencc_error_free)> err(
            opencc_last_error(), opencc_error_free);
        return err ? std::string(err.get()) : std::string{};
    }

    // Clears only the calling thread's native last-error state.
    static void clearLastError() noexcept {
        opencc_clear_last_error();
    }

    // Converts a config name to a numeric id.
    // Returns 0 when the name is invalid.
    [[nodiscard]] static opencc_config_t
    config_name_to_id(const std::string_view name) noexcept {
        opencc_config_t id = 0;
        return lookupConfigId(name, id) ? id : 0;
    }

    // Converts a numeric config id to its canonical lowercase name.
    // Returns an empty view for invalid ids.
    [[nodiscard]] static std::string_view
    config_id_to_name(const opencc_config_t configId) noexcept {
        return configIdToName(configId);
    }

private:
    void *opencc_ = nullptr;
    opencc_config_t configId_ = OPENCC_CONFIG_S2T;
    bool punctuationEnabled_ = false;
    std::string configName_;
    bool useConfigName_ = false;

    [[nodiscard]] static void *createCustomOpencc(
        const std::vector<CustomDictSpec> &specs
    ) {
        std::vector<std::vector<opencc_custom_pair_t> > ffiPairArrays;
        ffiPairArrays.reserve(specs.size());

        for (const CustomDictSpec &spec: specs) {
            std::vector<opencc_custom_pair_t> ffiPairs;
            ffiPairs.reserve(spec.pairs.size());

            for (const auto &[source, target]: spec.pairs) {
                ffiPairs.push_back({
                    source.c_str(),
                    target.c_str(),
                });
            }

            ffiPairArrays.push_back(std::move(ffiPairs));
        }

        std::vector<opencc_custom_dict_spec_t> ffiSpecs;
        ffiSpecs.reserve(specs.size());

        for (std::size_t i = 0; i < specs.size(); ++i) {
            const CustomDictSpec &spec = specs[i];
            const auto &ffiPairs = ffiPairArrays[i];

            ffiSpecs.push_back({
                spec.slot,
                spec.mode,
                ffiPairs.empty() ? nullptr : ffiPairs.data(),
                ffiPairs.size(),
            });
        }

        void *instance = opencc_new_custom(
            ffiSpecs.empty() ? nullptr : ffiSpecs.data(),
            ffiSpecs.size()
        );

        if (!instance) {
            std::string error = lastError();
            if (error.empty()) {
                error = "Failed to initialize custom OpenCC instance.";
            }
            throw std::runtime_error(error);
        }

        return instance;
    }

    static void cleanupOpencc(const void *p) noexcept {
        if (p) opencc_delete(p);
    }

    void cleanup() noexcept {
        cleanupOpencc(opencc_);
        opencc_ = nullptr;
    }

    [[nodiscard]] static bool lookupConfigId(
        const std::string_view name,
        opencc_config_t &outId
    ) {
        const std::string owned(name);
        opencc_config_t parsed = 0;
        const bool ok = opencc_config_name_to_id(owned.c_str(), &parsed);
        if (ok) {
            outId = parsed;
        }
        return ok;
    }

    [[nodiscard]] static std::string_view configIdToName(const opencc_config_t id) noexcept {
        const char *name = opencc_config_id_to_name(id);
        if (!name) return {};
        return name;
    }

    [[nodiscard]] static std::string invalidConfigMessage(const std::string_view configName) {
        return std::string("Invalid config: ") + std::string(configName);
    }

    [[nodiscard]] static std::string takeLastErrorText() {
        return lastError();
    }

    // Adopt an allocated C API result and always release it, including when
    // copying to std::string throws. NULL retains the existing error contract.
    [[nodiscard]] static std::string takeNativeString(char *raw) {
        const std::unique_ptr<char, decltype(&opencc_string_free)> output(
            raw, opencc_string_free);

        if (!output)
            return takeLastErrorText();

        return {output.get()};
    }

    // Low-level bridge used by the string-returning conversion helpers.
    // The returned string may be converted text or a native error message.
    [[nodiscard]] std::string convertByCfg(const std::string_view input,
                                           const opencc_config_t cfg,
                                           const bool punctuation) const {
        opencc_utf8_buffer_t buffer{};
        const std::unique_ptr<opencc_utf8_buffer_t, decltype(&opencc_utf8_buffer_free)>
            output(&buffer, opencc_utf8_buffer_free);
        if (!opencc_convert_cfg_utf8(opencc_, input.data(), input.size(),
                                     cfg, punctuation, output.get())) {
            return takeLastErrorText();
        }
        if (buffer.len == 0) return {};
        return {buffer.data, buffer.len};
    }

    [[nodiscard]] std::string convertByCfgCstr(const char *input,
                                               const opencc_config_t cfg,
                                               const bool punctuation) const {
        return takeNativeString(opencc_convert_cfg(opencc_, input, cfg, punctuation));
    }

    // Use the legacy string-config call for invalid names so it records the
    // same diagnostic, including UTF-8 and argument validation precedence.
    [[nodiscard]] std::string convertByName(const std::string_view input,
                                            const std::string_view configName,
                                            const bool punctuation) const {
        opencc_config_t parsed = 0;
        if (lookupConfigId(configName, parsed)) {
            return convertByCfg(input, parsed, punctuation);
        }
        const std::string in(input);
        const std::string cfg(configName);
        return takeNativeString(opencc_convert(
            opencc_, in.c_str(), cfg.c_str(), punctuation));
    }

    // Low-level bridge for the explicit-length buffer API.
    // The helper performs a size query followed by a write call and returns the
    // native last-error text if either native step fails.
    [[nodiscard]] std::string convertByCfgMemLen(
        const std::string_view input,
        const opencc_config_t cfg,
        const bool punctuation
    ) const {
        if (input.empty()) return {};

        size_t required = 0;

        const bool ok_query = opencc_convert_cfg_mem_len(
            opencc_,
            input.data(),
            input.size(),
            cfg,
            punctuation,
            nullptr,
            0,
            &required);

        if (!ok_query || required == 0) {
            return takeLastErrorText();
        }

        std::string output;
        output.resize(required);

        const bool ok_write = opencc_convert_cfg_mem_len(
            opencc_,
            input.data(),
            input.size(),
            cfg,
            punctuation,
            output.data(),
            output.size(),
            &required);

        if (!ok_write || required == 0) {
            return takeLastErrorText();
        }

        output.resize(required - 1);
        return output;
    }

    using StringTransformFn = char *(*)(const void *, const char *);

    [[nodiscard]] std::string transformString(
        const std::string_view input,
        const StringTransformFn fn
    ) const {
        const std::string in(input);
        return takeNativeString(fn(opencc_, in.c_str()));
    }
};
