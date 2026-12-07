#include "opencc_fmmseg_capi.h"

#include <assert.h>
#include <string.h>

static void check_error(const char *expected) {
    char *error = opencc_last_error();
    assert(error && strcmp(error, expected) == 0);
    opencc_error_free(error);
}

int main(void) {
    void *instance = opencc_new();
    assert(instance);
    const char input[] = u8"汉字\0𠀀🦀";
    const char expected[] = u8"漢字\0𠀀🦀";
    opencc_utf8_buffer_t result;

    for (int i = 0; i < 512; ++i) {
        assert(opencc_convert_cfg_utf8(instance, input, sizeof input - 1,
                                       OPENCC_CONFIG_S2T, false, &result));
        assert(result.len == sizeof expected - 1);
        assert(memcmp(result.data, expected, result.len) == 0);
        opencc_utf8_buffer_free(&result);
        assert(!result.data && !result.len && !result.capacity);
    }
    opencc_utf8_buffer_free(&result);
    opencc_utf8_buffer_free(NULL);

    const char *plain = u8"“汉字”𠀀🦀";
    char *legacy = opencc_convert_cfg(instance, plain, OPENCC_CONFIG_S2T, true);
    assert(legacy);
    assert(opencc_convert_cfg_utf8(instance, plain, strlen(plain), OPENCC_CONFIG_S2T,
                                   true, &result));
    assert(result.len == strlen(legacy));
    assert(memcmp(result.data, legacy, result.len) == 0);
    opencc_utf8_buffer_free(&result);
    opencc_string_free(legacy);

    assert(!opencc_convert_cfg_utf8(instance, "\xF0\x9F", 2, OPENCC_CONFIG_S2T,
                                    false, &result));
    assert(!result.data && !result.len && !result.capacity);
    opencc_utf8_buffer_free(&result);
    check_error("Invalid UTF-8 input");

    assert(!opencc_convert_cfg_utf8(instance, input, sizeof input - 1, 999,
                                    false, &result));
    check_error("Invalid config: 999");
    assert(!opencc_convert_cfg_utf8(instance, NULL, 1, OPENCC_CONFIG_S2T,
                                    false, &result));
    assert(!opencc_convert_cfg_utf8(instance, input, sizeof input - 1,
                                    OPENCC_CONFIG_S2T, false, NULL));
    check_error("Invalid output buffer");
    assert(opencc_convert_cfg_utf8(instance, NULL, 0, OPENCC_CONFIG_S2T, false, &result));
    assert(!result.data && !result.len && !result.capacity);
    check_error("No error");
    opencc_utf8_buffer_free(&result);
    opencc_delete(instance);
}
