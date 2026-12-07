#include "OpenccFmmsegHelper.hpp"

#include <cassert>

int main() {
    OpenccFmmsegHelper cc;
    constexpr char input[] = u8"汉字\0𠀀🦀!";
    constexpr char expected[] = u8"漢字\0𠀀🦀";
    const std::string_view bounded(input, sizeof input - 2);
    const std::string result(expected, sizeof expected - 1);

    for (int i = 0; i < 512; ++i) {
        assert(cc.convert_cfg(bounded, OPENCC_CONFIG_S2T) == result);
        assert(cc.convert(bounded, "S2T") == result);
    }
    cc.setConfig("s2t");
    assert(cc.convert(bounded) == result);
    assert(cc.convert_cfg_cstr(input, OPENCC_CONFIG_S2T) == u8"漢字");

    for (opencc_config_t id = OPENCC_CONFIG_S2T; id <= OPENCC_CONFIG_SEAL2T; ++id) {
        const char *name = opencc_config_id_to_name(id);
        assert(name);
        assert(cc.convert(bounded, name, true) == cc.convert_cfg(bounded, id, true));
    }

    assert(cc.convert_cfg(bounded, 999) == "Invalid config: 999");
    assert(cc.lastError() == "Invalid config: 999");
    assert(cc.convert_cfg({}).empty());
    assert(cc.lastError() == "Invalid config: 999");
    assert(cc.convert(bounded, "bad") == "Invalid config: bad");
    assert(cc.convert(bounded, "\xFF") == "Invalid UTF-8 config string");
    assert(cc.convert_cfg("\xFF") == "Invalid UTF-8 input");
    assert(cc.convert_cfg(bounded) == result);
    assert(cc.lastError() == "No error");
}
