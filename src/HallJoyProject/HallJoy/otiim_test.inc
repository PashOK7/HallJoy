// Production A0 route replay. No device discovery or keyboard I/O.
int Otiim_Test() {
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
    for (auto pid : {0xaf08, 0xaf28, 0xfb3b}) {
        a.ProductID = static_cast<USHORT>(pid);
        if (MatchesA0Collection(a, caps)) return 2;
    }
    for (bool br : {false, true}) {
        a.ProductID = br ? 0xfb52 : 0xfb3a;
        auto path = br ? L"hid#vid_19f5&pid_fb52&mi_01" : L"hid#vid_19f5&pid_fb3a&mi_01";
        if (!A0Path(path) || A0Path(L"hid#vid_19f5&pid_fb3a&mi_00")) return 3;
        caps.Usage = 6;
        if (MatchesA0Collection(a, caps)) return 4;
        caps.Usage = 0;
        caps.OutputReportByteLength = 64;
        if (MatchesA0Collection(a, caps)) return 5;
        caps.OutputReportByteLength = 65;
        for (bool changed : {false, true}) {
            a.VersionNumber = changed ? 0x107 : 0x103;
            if (!MatchesA0Collection(a, caps)) return 6;
            Target source{path, changed ? L"" : L"K729RGB-M", kVid, a.ProductID, 1, 0, 65};
            physical_analog::Publication values;
            auto session = A0Stream::Bind(values, source);
            if (session.size != (br ? 89u : 87u) || values.Owns(0x87) != br ||
                values.Owns(0x64) != br || !values.Owns(0x409)) return 7;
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
            frame[6] = 7;
            if (parse() != Packet::Invalid) return 11;
            const unsigned stroke = changed ? 401 : 351;
            frame[15] = static_cast<BYTE>(stroke >> 8);
            frame[16] = static_cast<BYTE>(stroke);
            if (A0Stream::Parse(source, frame, 64, sample) != Packet::Invalid) return 12;
            frame[3] = 3;
            if (parse() != Packet::Ignore) return 13;
            frame[3] = 0;
            auto publish = [&](BYTE key, unsigned pos, unsigned now) {
                frame[4] = key;
                frame[7] = static_cast<BYTE>(pos >> 8);
                frame[8] = static_cast<BYTE>(pos);
                if (parse() != Packet::Travel) return -1;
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
            if (!(keyboard_support::NativeNotice(native.protocol, info.verifiedLayoutToken,
                true, a.ProductID) & keyboard_support::Redragon)) return 15;
            KeyboardLayout_UpdateAutomatic(true, input);
            if (!KeyboardLayout_IsAutomaticLocked() || unsigned(KeyboardLayout_Count()) != session.size ||
                wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()),
                    br ? L"Redragon Otiim Magnetic K729RGB-M ABNT2" : L"Redragon Otiim Magnetic K729RGB-M ANSI"))
                return 16;
            for (int i = 0; i < KeyboardLayout_Count(); ++i)
                if (!values.Owns(KeyboardLayout_Data()[i].hid)) return 17;
            if (publish(7, stroke, 150) != 2 || values.ReadDepth(7, 150).value != 1.0f ||
                publish(26, stroke + 1, 200) != -1 ||
                values.ReadDepth(26, 3000, 500, true).value != 157.0f/stroke ||
                publish(7, 0, 3100) != 1 || values.ReadDepth(7, 3100).value ||
                publish(26, 0, 3200) != 0 || values.ReadDepth(26, 3200).value) return 18;
            if (publish(44, stroke, 3300) != 1 || !values.Clear() || values.Owns(44) ||
                values.ReadDepth(44, 3301).value) return 19;
        }
    }
    constexpr char receipt[] = "OTIIM_SELF_TEST=PASS scenarios=4 negatives=9 proof_to_subscribe=1 "
        "first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n";
    DWORD bytes = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), receipt, sizeof(receipt)-1, &bytes, nullptr);
    return 0;
}
