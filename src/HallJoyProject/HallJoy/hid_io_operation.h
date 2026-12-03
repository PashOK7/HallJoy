#pragma once

#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_windows_hid_io.h"

class HidIoOperation final
{
public:
    enum class StartResult : uint32_t { Completed, Pending, Failed };

    explicit HidIoOperation(HANDLE handle, HANDLE reusableEvent = nullptr) {
        halljoy_win_hid_init_v1(&operation_, handle, reusableEvent);
    }

    HidIoOperation(const HidIoOperation&) = delete;
    HidIoOperation& operator=(const HidIoOperation&) = delete;
    ~HidIoOperation() { halljoy_win_hid_destroy_v1(&operation_); }

    bool IsValid() const {
        return operation_.device && operation_.device != INVALID_HANDLE_VALUE && Event();
    }

    HANDLE Event() const { return operation_.overlapped.hEvent; }

    StartResult StartRead(void* buffer, DWORD length, DWORD* error) {
        return Start(HALLJOY_HID_READ, buffer, length, 0, nullptr, 0, error);
    }

    StartResult StartWrite(const void* buffer, DWORD length, DWORD* error) {
        return Start(HALLJOY_HID_WRITE, const_cast<void*>(buffer), length, 0, nullptr, 0, error);
    }

    StartResult StartControl(DWORD code, void* input, DWORD inputLength,
                             void* output, DWORD outputLength, DWORD* error) {
        return Start(HALLJOY_HID_CONTROL_REQUEST, input, inputLength, code, output, outputLength, error);
    }

    DWORD Wait(DWORD timeout, HANDLE cancel = nullptr) const {
        return halljoy_win_hid_wait_v1(&operation_, cancel, timeout);
    }

    bool Finish(DWORD* transferred, DWORD* error, bool wait) {
        return FinishOperation(transferred, error, wait, false);
    }

    bool CancelAndDrain(DWORD* transferred, DWORD* error) {
        return FinishOperation(transferred, error, true, true);
    }

private:
    StartResult Start(HallJoyWindowsHidMode mode, void* input, DWORD inputLength,
                      DWORD code, void* output, DWORD outputLength, DWORD* error) {
        uint32_t nativeError = 0;
        const auto started = halljoy_win_hid_start_v1(&operation_, mode, input, inputLength,
            code, output, outputLength, &nativeError);
        if (error) *error = nativeError;
        return static_cast<StartResult>(started);
    }

    bool FinishOperation(DWORD* transferred, DWORD* error, bool wait, bool cancel) {
        HallJoyWindowsHidCompletionV1 result{};
        const auto ok = halljoy_win_hid_finish_v1(&operation_, wait, cancel, &result);
        if (transferred) *transferred = result.transferred;
        if (error) *error = result.error;
        return ok != 0;
    }

    HallJoyWindowsHidOperationV1 operation_;
};
#else
// The standalone C++ fixtures and legacy configuration provide their original Win32 transport.

// Owns the lifetime of a single overlapped Win32 I/O request.
//
// CancelIoEx() only requests cancellation; it does not guarantee that the
// operation has completed when it returns. The OVERLAPPED structure, event and
// caller-owned buffer therefore have to remain alive until GetOverlappedResult
// observes the final completion (normally ERROR_OPERATION_ABORTED after a
// successful cancellation).
class HidIoOperation final
{
public:
    enum class StartResult
    {
        Completed,
        Pending,
        Failed,
    };

    explicit HidIoOperation(HANDLE handle, HANDLE reusableEvent = nullptr)
        : handle_(handle), event_(reusableEvent), ownsEvent_(reusableEvent == nullptr)
    {
        if (ownsEvent_)
            event_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    }

    HidIoOperation(const HidIoOperation&) = delete;
    HidIoOperation& operator=(const HidIoOperation&) = delete;

    ~HidIoOperation()
    {
        // This is a last-resort safety net. Normal paths should explicitly call
        // Finish() or CancelAndDrain() so the final error can be handled.
        if (active_)
            CancelAndDrain(nullptr, nullptr);
        if (ownsEvent_ && event_)
            CloseHandle(event_);
    }

    bool IsValid() const
    {
        return handle_ && handle_ != INVALID_HANDLE_VALUE && event_;
    }

    HANDLE Event() const
    {
        return event_;
    }

    StartResult StartRead(void* buffer, DWORD length, DWORD* outError)
    {
        return StartIo(false, buffer, length, outError);
    }

    StartResult StartWrite(const void* buffer, DWORD length, DWORD* outError)
    {
        return StartIo(true, const_cast<void*>(buffer), length, outError);
    }

    // Feature IOCTLs use the same cancel/drain ownership as interrupt I/O.
    StartResult StartControl(DWORD code, void* input, DWORD inputLength,
                             void* output, DWORD outputLength, DWORD* outError)
    {
        if (outError) *outError = ERROR_SUCCESS;
        if (!IsValid() || active_ || !ResetEvent(event_)) {
            if (outError) *outError = ERROR_INVALID_PARAMETER;
            return StartResult::Failed;
        }
        overlapped_ = OVERLAPPED{};
        overlapped_.hEvent = event_;
        const BOOL ok = DeviceIoControl(handle_, code, input, inputLength,
            output, outputLength, nullptr, &overlapped_);
        const DWORD error = ok ? ERROR_SUCCESS : GetLastError();
        if (ok || error == ERROR_IO_PENDING) {
            active_ = true;
            return ok ? StartResult::Completed : StartResult::Pending;
        }
        if (outError) *outError = error;
        return StartResult::Failed;
    }

    DWORD Wait(DWORD timeoutMs) const
    {
        if (!active_ || !event_)
            return WAIT_FAILED;
        return WaitForSingleObject(event_, timeoutMs);
    }

    bool Finish(DWORD* outTransferred, DWORD* outError, bool wait)
    {
        if (outTransferred) *outTransferred = 0;
        if (outError) *outError = ERROR_SUCCESS;
        if (!active_)
        {
            if (outError) *outError = ERROR_INVALID_FUNCTION;
            return false;
        }

        DWORD transferred = 0;
        BOOL ok = GetOverlappedResult(handle_, &overlapped_, &transferred, wait ? TRUE : FALSE);
        DWORD err = ok ? ERROR_SUCCESS : GetLastError();
        if (!ok && err == ERROR_IO_INCOMPLETE)
        {
            // The caller asked for a non-blocking reap before completion. Keep
            // ownership active so the destructor can still cancel and drain.
            if (outError) *outError = err;
            return false;
        }
        active_ = false;

        if (outTransferred) *outTransferred = transferred;
        if (outError) *outError = err;
        return ok != FALSE;
    }

    // Requests cancellation and then waits until the request has reached a
    // terminal state. Returning false is still safe: the OVERLAPPED is no
    // longer active; outError contains the final completion error.
    bool CancelAndDrain(DWORD* outTransferred, DWORD* outError)
    {
        if (outTransferred) *outTransferred = 0;
        if (outError) *outError = ERROR_SUCCESS;
        if (!active_)
            return true;

        if (!CancelIoEx(handle_, &overlapped_))
        {
            DWORD cancelErr = GetLastError();
            // ERROR_NOT_FOUND means the operation already completed between the
            // wait result and CancelIoEx. It still must be reaped below.
            if (cancelErr != ERROR_NOT_FOUND && outError)
                *outError = cancelErr;
        }

        DWORD transferred = 0;
        BOOL ok = GetOverlappedResult(handle_, &overlapped_, &transferred, TRUE);
        DWORD finalErr = ok ? ERROR_SUCCESS : GetLastError();
        active_ = false;

        if (outTransferred) *outTransferred = transferred;
        if (outError) *outError = finalErr;
        return ok != FALSE || finalErr == ERROR_OPERATION_ABORTED;
    }

private:
    StartResult StartIo(bool write, void* buffer, DWORD length, DWORD* outError)
    {
        if (outError) *outError = ERROR_SUCCESS;
        if (!IsValid() || !buffer || length == 0 || active_)
        {
            if (outError) *outError = ERROR_INVALID_PARAMETER;
            return StartResult::Failed;
        }

        if (!ResetEvent(event_))
        {
            if (outError) *outError = GetLastError();
            return StartResult::Failed;
        }
        overlapped_ = OVERLAPPED{};
        overlapped_.hEvent = event_;

        BOOL ok = write
            ? WriteFile(handle_, buffer, length, nullptr, &overlapped_)
            : ReadFile(handle_, buffer, length, nullptr, &overlapped_);

        if (ok)
        {
            active_ = true;
            return StartResult::Completed;
        }

        DWORD err = GetLastError();
        if (err == ERROR_IO_PENDING)
        {
            active_ = true;
            return StartResult::Pending;
        }

        if (outError) *outError = err;
        return StartResult::Failed;
    }

    HANDLE handle_ = nullptr;
    HANDLE event_ = nullptr;
    bool ownsEvent_ = false;
    bool active_ = false;
    OVERLAPPED overlapped_{};
};

#endif

#if defined(_WIN32)
namespace halljoy::hid {
inline HANDLE OpenDevice(const wchar_t* path, DWORD access, DWORD share, DWORD flags) {
#if defined(HALLJOY_RUST_MAPPING)
    return halljoy_win_hid_open_v1(path, access, share, flags);
#else
    return CreateFileW(path, access, share, nullptr, OPEN_EXISTING, flags, nullptr);
#endif
}
}
#endif
