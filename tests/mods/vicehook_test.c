/* A ViceHook test mod for Keystone: imports ViceHook.dll's API by its import
 * table, as real ViceHook .asi mods do, registers a script, and logs a line and
 * shows a notification once the game runs. Used to check the hand-off to
 * VISE's ViceHook bridge (ViceHook.dll, ViceHook 0.6.0's exports). */
#include <windows.h>

__declspec(dllimport) void scriptRegister(HMODULE module, void (*main)(void));
__declspec(dllimport) void scriptWait(DWORD ms);
__declspec(dllimport) void logLine(const char *utf8);
__declspec(dllimport) void showNotification(const char *utf8);

static HMODULE g_self;

static void test_main(void) {
    logLine("[keystone.vicehook-test] script started");
    showNotification("Keystone: ViceHook mod running");
    for (int n = 0;; n++) {
        if (n % 60 == 0) logLine("[keystone.vicehook-test] heartbeat");
        scriptWait(1000);
    }
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        g_self = self;
        scriptRegister(self, test_main);
    }
    return TRUE;
}
