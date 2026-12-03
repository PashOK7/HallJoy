#include <cassert>
#include <atomic>
#include <cstdint>

using DWORD = std::uint32_t;
using BOOL = int;
using HANDLE = void*;

struct OVERLAPPED
{
    std::uintptr_t Internal = 0;
    std::uintptr_t InternalHigh = 0;
    DWORD Offset = 0;
    DWORD OffsetHigh = 0;
    HANDLE hEvent = nullptr;
};

constexpr BOOL TRUE = 1;
constexpr BOOL FALSE = 0;
constexpr DWORD ERROR_SUCCESS = 0;
constexpr DWORD ERROR_BAD_LENGTH = 24;
constexpr DWORD ERROR_DEVICE_NOT_CONNECTED = 1167;
constexpr DWORD ERROR_INVALID_FUNCTION = 1;
constexpr DWORD ERROR_INVALID_PARAMETER = 87;
constexpr DWORD ERROR_IO_INCOMPLETE = 996;
constexpr DWORD ERROR_IO_PENDING = 997;
constexpr DWORD ERROR_OPERATION_ABORTED = 995;
constexpr DWORD ERROR_NOT_FOUND = 1168;
constexpr DWORD WAIT_OBJECT_0 = 0;
constexpr DWORD WAIT_TIMEOUT = 258;
constexpr DWORD WAIT_FAILED = 0xFFFFFFFFu;
#define INVALID_HANDLE_VALUE ((HANDLE)(std::intptr_t)-1)

namespace fake_winapi
{
    int eventStorage = 0;
    int deviceStorage = 0;
    DWORD error = ERROR_SUCCESS;
    bool pending = false;
    bool cancelled = false;
    bool completed = false;
    int cancelCalls = 0;
    int blockingDrainCalls = 0;
    int readCalls = 0;
    int waitCalls = 0;
    int completeAfterWaits = 0;
    int stopAfterWaits = 0;
    DWORD completionError = ERROR_SUCCESS;
    std::atomic<bool>* stop = nullptr;

    void Reset()
    {
        error = ERROR_SUCCESS;
        pending = false;
        cancelled = false;
        completed = false;
        cancelCalls = 0;
        blockingDrainCalls = 0;
        readCalls = waitCalls = completeAfterWaits = stopAfterWaits = 0;
        completionError = ERROR_SUCCESS;
        stop = nullptr;
    }
}

DWORD GetLastError() { return fake_winapi::error; }
HANDLE CreateEventW(void*, BOOL, BOOL, const wchar_t*) { return &fake_winapi::eventStorage; }
BOOL CloseHandle(HANDLE) { return TRUE; }
BOOL ResetEvent(HANDLE) { return TRUE; }
DWORD WaitForSingleObject(HANDLE, DWORD) {
    using namespace fake_winapi;
    ++waitCalls;
    if (stop && waitCalls == stopAfterWaits) stop->store(true);
    if (waitCalls == completeAfterWaits) {
        pending = false;
        completed = true;
    }
    return pending ? WAIT_TIMEOUT : WAIT_OBJECT_0;
}
BOOL ReadFile(HANDLE, void*, DWORD, DWORD*, OVERLAPPED*)
{
    ++fake_winapi::readCalls;
    fake_winapi::pending = true;
    fake_winapi::error = ERROR_IO_PENDING;
    return FALSE;
}
BOOL WriteFile(HANDLE, void*, DWORD, DWORD*, OVERLAPPED*)
{
    fake_winapi::pending = true;
    fake_winapi::error = ERROR_IO_PENDING;
    return FALSE;
}
BOOL DeviceIoControl(HANDLE h, DWORD, void* input, DWORD inputLength,
                     void*, DWORD, DWORD* bytes, OVERLAPPED* ov)
{
    return WriteFile(h, input, inputLength, bytes, ov);
}
BOOL CancelIoEx(HANDLE, OVERLAPPED*)
{
    ++fake_winapi::cancelCalls;
    fake_winapi::cancelled = true;
    return TRUE;
}
BOOL GetOverlappedResult(HANDLE, OVERLAPPED*, DWORD* bytes, BOOL wait)
{
    if (wait)
        ++fake_winapi::blockingDrainCalls;
    if (fake_winapi::cancelled)
    {
        fake_winapi::pending = false;
        fake_winapi::error = ERROR_OPERATION_ABORTED;
        if (bytes) *bytes = 0;
        return FALSE;
    }
    if (fake_winapi::completed)
    {
        fake_winapi::pending = false;
        if (bytes) *bytes = 64;
        fake_winapi::error = fake_winapi::completionError;
        return fake_winapi::error == ERROR_SUCCESS;
    }
    fake_winapi::error = ERROR_IO_INCOMPLETE;
    return FALSE;
}

#if defined(_WIN32)
constexpr DWORD OPEN_EXISTING = 3;
constexpr DWORD testAccess = 0x80000000u;
constexpr DWORD testShare = 3;
constexpr DWORD testFlags = 0x40000000u;
const wchar_t devicePath[] = L"fake HID device";

HANDLE CreateFileW(const wchar_t* path, DWORD access, DWORD share, void* security,
    DWORD creation, DWORD flags, HANDLE templateFile)
{
    assert(path == devicePath && access == testAccess && share == testShare && flags == testFlags);
    assert(creation == OPEN_EXISTING && security == nullptr && templateFile == nullptr);
    return &fake_winapi::deviceStorage;
}
#endif

#include "../HallJoy/hid_interrupt_read.h"

int main()
{
#if defined(_WIN32)
    assert(halljoy::hid::OpenDevice(devicePath, testAccess, testShare, testFlags) == &fake_winapi::deviceStorage);
#endif
    std::uint8_t data[64]{};

    fake_winapi::Reset();
    {
        HidIoOperation io(&fake_winapi::deviceStorage);
        DWORD error = ERROR_SUCCESS;
        assert(io.StartRead(data, 64, &error) == HidIoOperation::StartResult::Pending);
        assert(io.Wait(1) == WAIT_TIMEOUT);
        assert(io.CancelAndDrain(nullptr, &error));
        assert(error == ERROR_OPERATION_ABORTED);
        assert(fake_winapi::cancelCalls == 1);
        assert(fake_winapi::blockingDrainCalls == 1);
    }
    assert(fake_winapi::cancelCalls == 1); // no second cancellation in destructor

    fake_winapi::Reset();
    {
        HidIoOperation io(&fake_winapi::deviceStorage);
        DWORD error = ERROR_SUCCESS;
        DWORD bytes = 0;
        assert(io.StartWrite(data, 64, &error) == HidIoOperation::StartResult::Pending);
        fake_winapi::pending = false;
        fake_winapi::completed = true;
        assert(io.Finish(&bytes, &error, false));
        assert(bytes == 64);
        assert(error == ERROR_SUCCESS);
    }
    assert(fake_winapi::cancelCalls == 0);

    fake_winapi::Reset();
    {
        HidIoOperation io(&fake_winapi::deviceStorage);
        DWORD error = ERROR_SUCCESS;
        DWORD bytes = 0;
        assert(io.StartRead(data, 64, &error) == HidIoOperation::StartResult::Pending);
        assert(!io.Finish(&bytes, &error, false));
        assert(error == ERROR_IO_INCOMPLETE);
        // The object must still own the request; its destructor cancels and drains it.
    }
    assert(fake_winapi::cancelCalls == 1);
    assert(fake_winapi::blockingDrainCalls == 1);

    std::atomic<bool> stop{false};
    const HANDLE device = &fake_winapi::deviceStorage;
    fake_winapi::Reset();
    fake_winapi::completeAfterWaits = 4;
    assert(halljoy::hid::ReadInterrupt(device, data, 64, stop, 50) == ERROR_SUCCESS);
    assert(fake_winapi::readCalls == 1 && fake_winapi::waitCalls == 4 && !fake_winapi::cancelCalls);

    fake_winapi::Reset();
    fake_winapi::completeAfterWaits = 2;
    fake_winapi::completionError = ERROR_DEVICE_NOT_CONNECTED;
    assert(halljoy::hid::ReadInterrupt(device, data, 64, stop, 50) == ERROR_DEVICE_NOT_CONNECTED);
    assert(!fake_winapi::cancelCalls);

    fake_winapi::Reset();
    fake_winapi::stop = &stop;
    fake_winapi::stopAfterWaits = 3;
    assert(halljoy::hid::ReadInterrupt(device, data, 64, stop, 50) == ERROR_OPERATION_ABORTED);
    assert(fake_winapi::readCalls == 1 && fake_winapi::waitCalls == 3 &&
        fake_winapi::cancelCalls == 1 && fake_winapi::blockingDrainCalls == 1);

    for (int iteration = 0; iteration < 100000; ++iteration)
    {
        fake_winapi::Reset();
        HidIoOperation io(&fake_winapi::deviceStorage);
        DWORD error = ERROR_SUCCESS;
        assert(io.StartRead(data, 64, &error) == HidIoOperation::StartResult::Pending);
        assert(io.CancelAndDrain(nullptr, &error));
        assert(error == ERROR_OPERATION_ABORTED);
        assert(fake_winapi::cancelCalls == 1);
        assert(fake_winapi::blockingDrainCalls == 1);
    }

    return 0;
}
