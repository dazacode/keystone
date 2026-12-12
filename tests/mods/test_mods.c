/* Test mods for the loader. Built three times with a different TEST_KIND:
 *   1 good:        starts a thread that writes heartbeat.txt beside the DLL every 2 s
 *   2 crash-start: crashes inside its own start-up (DllMain)
 *   3 crash-later: starts a thread that crashes after 20 s
 *   4 fastfail:    ends the whole game while it loads (__fastfail: no handler can catch it)
 * They touch nothing but their own folder. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <intrin.h>

static wchar_t g_dir[MAX_PATH];

static DWORD WINAPI heartbeat(LPVOID p) {
    (void)p;
    wchar_t path[MAX_PATH];
    _snwprintf_s(path, MAX_PATH, _TRUNCATE, L"%s\\heartbeat.txt", g_dir);
    for (unsigned n = 1;; n++) {
        char buf[64];
        SYSTEMTIME t;
        GetLocalTime(&t);
        int len = _snprintf_s(buf, sizeof buf, _TRUNCATE, "%u %02u:%02u:%02u\r\n", n, t.wHour, t.wMinute, t.wSecond);
        HANDLE h = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_ALWAYS, 0, NULL);
        if (h != INVALID_HANDLE_VALUE) {
            DWORD w;
            WriteFile(h, buf, len, &w, NULL);
            CloseHandle(h);
        }
        Sleep(2000);
    }
}

static DWORD WINAPI crash_later(LPVOID p) {
    (void)p;
    Sleep(20000);
    volatile int *bad = NULL;
    *bad = 1;
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(self);
    GetModuleFileNameW(self, g_dir, MAX_PATH);
    *wcsrchr(g_dir, L'\\') = 0;
#if TEST_KIND == 1
    CloseHandle(CreateThread(NULL, 0, heartbeat, NULL, 0, NULL));
#elif TEST_KIND == 2
    volatile int *bad = NULL;
    *bad = 1;
#elif TEST_KIND == 3
    CloseHandle(CreateThread(NULL, 0, crash_later, NULL, 0, NULL));
#elif TEST_KIND == 4
    __fastfail(7 /* FAST_FAIL_FATAL_APP_EXIT */);
#endif
    return TRUE;
}
