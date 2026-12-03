#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "virtual_controller_frame.h"

namespace halljoy::linux_port
{
// One kernel input event, independent of <linux/input.h> so the frame
// translation can be unit-tested without /dev/uinput.
struct PadEvent final
{
    std::uint16_t type = 0;
    std::uint16_t code = 0;
    std::int32_t value = 0;
};

// Translates a HallJoy frame into the events the Linux xpad driver would emit
// for a wired Xbox 360 pad. Only controls that differ from `previous` are
// emitted; a trailing SYN_REPORT is appended when anything changed.
// With `full` set every control is emitted (used for the first frame).
void TranslateFrame(const controller::VirtualControllerFrameV1& previous,
    const controller::VirtualControllerFrameV1& next, bool full,
    std::vector<PadEvent>& out);

// Virtual Xbox 360 compatible pad through /dev/uinput. Games, SDL and Steam
// see it like an xpad device (045e:028e), so no extra mapping is needed.
class UinputPad final
{
public:
    UinputPad() = default;
    ~UinputPad();
    UinputPad(const UinputPad&) = delete;
    UinputPad& operator=(const UinputPad&) = delete;

    bool Create(int padIndex, const std::string& devicePath, std::string& error);
    void Destroy() noexcept;
    bool Submit(const controller::VirtualControllerFrameV1& frame, std::string& error);

private:
    int fd_ = -1;
    bool sentFirst_ = false;
    controller::VirtualControllerFrameV1 last_{};
    std::vector<PadEvent> scratch_;
};
}
