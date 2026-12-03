// Fake libwooting_analog_sdk.so for end-to-end tests of halljoy-linux.
// Plays a fixed key script: W ramps down/up, then Space, then nothing.
// Exports only the C functions halljoy-linux resolves.
#include <chrono>

namespace
{
std::chrono::steady_clock::time_point g_start;
}

extern "C"
{
    int wooting_analog_initialise()
    {
        g_start = std::chrono::steady_clock::now();
        return 1; // one device
    }
    int wooting_analog_uninitialise()
    {
        return 1;
    }
    int wooting_analog_set_keycode_mode(unsigned int mode)
    {
        return mode == 0 ? 1 : -1996;
    }
    int wooting_analog_read_full_buffer(unsigned short* codes, float* values, unsigned int length)
    {
        if (length < 2) return -1996;
        const double t = std::chrono::duration<double>(std::chrono::steady_clock::now() - g_start).count();
        if (t < 0.15)
        {
            codes[0] = 26;
            values[0] = 1.0f;
            return 1;
        } // W full -> LY up
        if (t < 0.30)
        {
            codes[0] = 26;
            values[0] = 0.5f;
            return 1;
        } // W half
        if (t < 0.45)
        {
            codes[0] = 44;
            values[0] = 1.0f;
            codes[1] = 4;
            values[1] = 1.0f;
            return 2;
        } // Space + A
        return 0; // released
    }
}
