#include "uinput_pad.h"

#include <cerrno>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/uinput.h>
#include <sys/ioctl.h>
#include <unistd.h>

namespace halljoy::linux_port
{
namespace
{
using controller::ButtonMask;
using controller::ButtonV1;

// Same key codes and order as the kernel xpad driver for Xbox 360 pads.
// Note: in Linux BTN_X == BTN_NORTH and BTN_Y == BTN_WEST, but xpad reports the
// Xbox X button (west) as BTN_X and Y (north) as BTN_Y; SDL's mapping for
// 045e:028e relies on exactly that.
struct ButtonCode
{
    ButtonV1 button;
    std::uint16_t code;
};
constexpr ButtonCode kButtons[] = {
    { ButtonV1::South, BTN_A },
    { ButtonV1::East, BTN_B },
    { ButtonV1::West, BTN_X },
    { ButtonV1::North, BTN_Y },
    { ButtonV1::LeftShoulder, BTN_TL },
    { ButtonV1::RightShoulder, BTN_TR },
    { ButtonV1::Select, BTN_SELECT },
    { ButtonV1::Start, BTN_START },
    { ButtonV1::Home, BTN_MODE },
    { ButtonV1::LeftStick, BTN_THUMBL },
    { ButtonV1::RightStick, BTN_THUMBR },
};

// XInput: +Y is up. Linux joystick convention (and xpad): +Y is down.
constexpr std::int32_t LinuxY(std::int16_t xinputY) noexcept
{
    return -1 - static_cast<std::int32_t>(xinputY);
}

constexpr std::int32_t HatX(std::uint64_t buttons) noexcept
{
    const bool left = (buttons & ButtonMask(ButtonV1::DpadLeft)) != 0;
    const bool right = (buttons & ButtonMask(ButtonV1::DpadRight)) != 0;
    return left == right ? 0 : (left ? -1 : 1);
}

constexpr std::int32_t HatY(std::uint64_t buttons) noexcept
{
    const bool up = (buttons & ButtonMask(ButtonV1::DpadUp)) != 0;
    const bool down = (buttons & ButtonMask(ButtonV1::DpadDown)) != 0;
    return up == down ? 0 : (up ? -1 : 1);
}

bool WriteAll(int fd, const void* data, std::size_t size)
{
    const auto* bytes = static_cast<const unsigned char*>(data);
    while (size > 0)
    {
        const ssize_t written = write(fd, bytes, size);
        if (written < 0)
        {
            if (errno == EINTR) continue;
            return false;
        }
        bytes += written;
        size -= static_cast<std::size_t>(written);
    }
    return true;
}

bool SetupAbs(int fd, std::uint16_t code, std::int32_t minimum, std::int32_t maximum)
{
    uinput_abs_setup setup{};
    setup.code = code;
    setup.absinfo.minimum = minimum;
    setup.absinfo.maximum = maximum;
    // HallJoy applies its own deadzones and curves; the kernel must not add more.
    setup.absinfo.fuzz = 0;
    setup.absinfo.flat = 0;
    return ioctl(fd, UI_ABS_SETUP, &setup) == 0;
}
}

void TranslateFrame(const controller::VirtualControllerFrameV1& previous,
    const controller::VirtualControllerFrameV1& next, bool full,
    std::vector<PadEvent>& out)
{
    out.clear();
    const auto emit = [&](std::uint16_t type, std::uint16_t code, std::int32_t before, std::int32_t after) {
        if (full || before != after) out.push_back({ type, code, after });
    };
    emit(EV_ABS, ABS_X, previous.leftStickX, next.leftStickX);
    emit(EV_ABS, ABS_Y, LinuxY(previous.leftStickY), LinuxY(next.leftStickY));
    emit(EV_ABS, ABS_RX, previous.rightStickX, next.rightStickX);
    emit(EV_ABS, ABS_RY, LinuxY(previous.rightStickY), LinuxY(next.rightStickY));
    emit(EV_ABS, ABS_Z, previous.leftTrigger, next.leftTrigger);
    emit(EV_ABS, ABS_RZ, previous.rightTrigger, next.rightTrigger);
    emit(EV_ABS, ABS_HAT0X, HatX(previous.buttons), HatX(next.buttons));
    emit(EV_ABS, ABS_HAT0Y, HatY(previous.buttons), HatY(next.buttons));
    for (const ButtonCode& button : kButtons)
    {
        const std::uint64_t mask = ButtonMask(button.button);
        emit(EV_KEY, button.code, (previous.buttons & mask) ? 1 : 0, (next.buttons & mask) ? 1 : 0);
    }
    if (!out.empty()) out.push_back({ EV_SYN, SYN_REPORT, 0 });
}

UinputPad::~UinputPad()
{
    Destroy();
}

bool UinputPad::Create(int padIndex, const std::string& devicePath, std::string& error)
{
    Destroy();
    const std::string path = devicePath.empty() ? std::string("/dev/uinput") : devicePath;
    fd_ = open(path.c_str(), O_WRONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd_ < 0)
    {
        error = "cannot open " + path + ": " + std::strerror(errno) +
            ". Install the HallJoy udev rule and re-login, or add your user to the 'input' group.";
        return false;
    }

    bool ok = ioctl(fd_, UI_SET_EVBIT, EV_KEY) == 0 && ioctl(fd_, UI_SET_EVBIT, EV_ABS) == 0;
    for (const ButtonCode& button : kButtons)
        ok = ok && ioctl(fd_, UI_SET_KEYBIT, button.code) == 0;
    for (std::uint16_t code : { ABS_X, ABS_Y, ABS_RX, ABS_RY, ABS_Z, ABS_RZ, ABS_HAT0X, ABS_HAT0Y })
        ok = ok && ioctl(fd_, UI_SET_ABSBIT, code) == 0;
    ok = ok && SetupAbs(fd_, ABS_X, -32768, 32767) && SetupAbs(fd_, ABS_Y, -32768, 32767) &&
        SetupAbs(fd_, ABS_RX, -32768, 32767) && SetupAbs(fd_, ABS_RY, -32768, 32767) &&
        SetupAbs(fd_, ABS_Z, 0, 255) && SetupAbs(fd_, ABS_RZ, 0, 255) &&
        SetupAbs(fd_, ABS_HAT0X, -1, 1) && SetupAbs(fd_, ABS_HAT0Y, -1, 1);

    uinput_setup setup{};
    setup.id.bustype = BUS_USB;
    setup.id.vendor = 0x045e;  // Same identity as a wired Xbox 360 pad so
    setup.id.product = 0x028e; // SDL/Steam/games apply their standard mapping.
    setup.id.version = 0x0110;
    std::snprintf(setup.name, sizeof(setup.name), "HallJoy Virtual X-Box 360 pad %d", padIndex + 1);
    ok = ok && ioctl(fd_, UI_DEV_SETUP, &setup) == 0 && ioctl(fd_, UI_DEV_CREATE) == 0;
    if (!ok)
    {
        error = std::string("cannot create the virtual gamepad: ") + std::strerror(errno);
        close(fd_);
        fd_ = -1;
        return false;
    }
    sentFirst_ = false;
    last_ = {};
    return true;
}

void UinputPad::Destroy() noexcept
{
    if (fd_ < 0) return;
    // Release everything before the device disappears so games never see a
    // stuck button from a pad that is being removed.
    std::string ignored;
    Submit(controller::VirtualControllerFrameV1{}, ignored);
    ioctl(fd_, UI_DEV_DESTROY);
    close(fd_);
    fd_ = -1;
}

bool UinputPad::Submit(const controller::VirtualControllerFrameV1& frame, std::string& error)
{
    if (fd_ < 0) return false;
    TranslateFrame(last_, frame, !sentFirst_, scratch_);
    if (scratch_.empty()) return true;
    for (const PadEvent& event : scratch_)
    {
        input_event raw{};
        raw.type = event.type;
        raw.code = event.code;
        raw.value = event.value;
        if (!WriteAll(fd_, &raw, sizeof(raw)))
        {
            error = std::string("uinput write failed: ") + std::strerror(errno);
            return false;
        }
    }
    last_ = frame;
    sentFirst_ = true;
    return true;
}
}
