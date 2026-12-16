// Production A0 route replay. No device discovery or keyboard I/O.
int CritHit_Test() {
    using namespace halljoy;
    using namespace halljoy::rust_hid_stream;
    using namespace halljoy::nuphy_rust;
    if (!KeyboardLayout_InitOverlayTestPresets()) return 1;
    KeyboardLayout_SetAutomatic(true);
    HIDD_ATTRIBUTES a{};
    HIDP_CAPS caps{};
    a.VendorID = kVid;
    caps.UsagePage = 1;
    caps.InputReportByteLength = caps.OutputReportByteLength = 65;
    a.ProductID = kCritHit;
    auto path = L"hid#vid_19f5&pid_9054&mi_01";
    a.VendorID = 0x1234;
    if (MatchesA0Collection(a, caps)) return 2;
    a.VendorID = kVid;
    if (!A0Path(path) || A0Path(L"hid#vid_19f5&pid_9054&mi_00")) return 3;
    caps.Usage = 6;
    if (MatchesA0Collection(a, caps)) return 4;
    caps.Usage = 0;
    caps.InputReportByteLength = 16;
    if (MatchesA0Collection(a, caps)) return 5;
    caps.InputReportByteLength = 65;
    for (bool changed : {false, true}) {
        caps.OutputReportByteLength = changed ? 0 : 65;
        a.VersionNumber = changed ? 0x107 : 0x103;
        if (!MatchesA0Collection(a, caps)) return 6;
        Target source{path, changed ? L"" : L"C-LAVA 81 PRO", kVid, a.ProductID, 1, 0, 65};
        physical_analog::Publication values;
        auto session = A0Stream::Bind(values, source);
        if (session.size != 81 || !values.Owns(0x409)) return 7;
        NativeAnalogBackendTelemetry info{};
        A0Stream::Describe(source, info);
        if (info.verifiedLayoutToken) return 8;
        Report frame{0, 0xaa, 0xa0};
        A0Stream::Sample sample{};
        auto parse = [&] { return A0Stream::Parse(source, frame, 65, sample); };
        if (parse() != Packet::Ignore) return 9;
        frame[1] = 0xa1;
        if (parse() != Packet::Ignore) return 10;
        frame[1] = 0xa0;
        frame[2] = 0x10;
        frame[4] = 0x1a;
        frame[5] = 3;
        frame[6] = 45; // 813 in the legacy field
        frame[16] = 5;
        if (parse() != Packet::Ignore) return 11;
        const unsigned stroke = changed ? 400 : 360;
        frame[15] = static_cast<BYTE>((stroke + 5) >> 8);
        frame[16] = static_cast<BYTE>(stroke + 5);
        if (A0Stream::Parse(source, frame, 16, sample) != Packet::Ignore) return 12;
        frame[3] = 3;
        if (parse() != Packet::Ignore) return 13;
        frame[3] = 0;
        auto publish = [&](BYTE key, unsigned pos, unsigned now) {
            frame[4] = key;
            frame[7] = static_cast<BYTE>(pos >> 8);
            frame[8] = static_cast<BYTE>(pos);
            const auto packet = parse();
            if (packet != Packet::Travel) return packet == Packet::Ignore ? -1 : -2;
            return int(A0Stream::Update(values, session, sample, now).active);
        };
        if (publish(26, 157, 100) != 1 || values.ReadDepth(26, 100).value != 157.0f/stroke)
            return 14;
        info.connected = true;
        A0Stream::Describe(source, info);
        BackendAnalogTelemetry input{};
        input.deviceCount = input.nativeIdentityDeviceCount = input.nativeProtocolCount = 1;
        auto& native = input.nativeProtocols[0];
        native.present = native.connected = true;
        native.vendorId = kVid;
        native.productId = a.ProductID;
        native.protocol = static_cast<std::uint16_t>(A0Stream::protocol);
        native.verifiedLayoutToken = info.verifiedLayoutToken;
        if (keyboard_support::NativeNotice(native.protocol, info.verifiedLayoutToken,
            true, a.ProductID) != 0) return 15;
        KeyboardLayout_UpdateAutomatic(true, input);
        if (!KeyboardLayout_IsAutomaticLocked() || unsigned(KeyboardLayout_Count()) != session.size ||
            wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()),
                L"CritHit C-LAVA 81 PRO ANSI"))
            return 16;
        for (int i = 0; i < KeyboardLayout_Count(); ++i)
            if (!values.Owns(KeyboardLayout_Data()[i].hid)) return 17;
        if (publish(7, stroke, 150) != 2 || values.ReadDepth(7, 150).value != 1.0f ||
            publish(26, stroke + 5, 200) != 2 || values.ReadDepth(26, 200).value != 1.0f ||
            publish(26, 65535, 205) != -1 ||
            values.ReadDepth(26, 3000, 500, true).value != 1.0f ||
            publish(7, 0, 3100) != 1 || values.ReadDepth(7, 3100).value ||
            publish(26, 0, 3200) != 0 || values.ReadDepth(26, 3200).value) return 18;
        if (publish(44, stroke, 3300) != 1 || !values.Clear() || values.Owns(44) ||
            values.ReadDepth(44, 3301).value) return 19;
    }
    constexpr char receipt[] = "CRITHIT_SELF_TEST=PASS scenarios=2 negatives=9 proof_to_subscribe=1 "
        "first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n";
    DWORD bytes = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), receipt, sizeof(receipt)-1, &bytes, nullptr);
    return 0;
}
