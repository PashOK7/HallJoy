#pragma once
#include <atomic>
#include "hid_io_operation.h"

namespace halljoy::hid {
inline DWORD ReadInterrupt(HANDLE handle, void* buffer, DWORD bytes,
                           const std::atomic<bool>& stop, DWORD waitMs) {
    if (stop.load()) return ERROR_OPERATION_ABORTED;
    HidIoOperation read(handle);
    DWORD error = ERROR_SUCCESS, transferred = 0;
    const auto start = read.StartRead(buffer, bytes, &error);
    if (start == HidIoOperation::StartResult::Failed) return error;
    if (start == HidIoOperation::StartResult::Pending) {
        for (;;) {
            if (stop.load()) return ERROR_OPERATION_ABORTED; // destructor cancels and drains
            const DWORD wait = read.Wait(waitMs);
            if (wait == WAIT_OBJECT_0) break;
            if (wait != WAIT_TIMEOUT) return GetLastError();
        }
    }
    if (!read.Finish(&transferred, &error, false)) return error;
    return transferred == bytes ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
}
}
