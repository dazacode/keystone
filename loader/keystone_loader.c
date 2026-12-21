/*
 * keystone-loader.dll: the barebones Keystone loader.
 *
 * A port loads this DLL from its own mods folder. VODKA: LARP_MODS_DIR points at
 * the boot folder holding it. Ports without that variable (larp, larp-more-better):
 * the tool puts a copy in the port's mods folder, and KEYSTONE_BOOT names the boot
 * folder; without that variable the copy does nothing. It then:
 *   1. reads boot.txt in the boot folder: one mod per line, "<mod-id>\t<full path of its DLL>[\tflags]",
 *      flags: "framework" (a framework mod), "vise" (VISE's core, started with its folder),
 *      in load order (the keystone tool writes it after checking the mods);
 *   2. loads each DLL with a guard around it, writing loading.json before each;
 *   3. watches for faults inside mod code: a fault in a thread the mod started is
 *      stopped (that thread only) so the game keeps running; any other fault in mod
 *      code is recorded so the tool can name the mod after a crash.
 * State lives in the parent folder (mods\.keystone\): loading.json, faults.txt,
 * results.txt, logs\<mod-id>.log, logs\keystone.log.
 *
 * Nothing else. Checking, ordering, fixing and UI belong to the keystone tool.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <wchar.h>
#include <stdlib.h>

#define MAX_MODS 256
#define ID_LEN 128

typedef struct {
    wchar_t id[ID_LEN];
    ULONG_PTR base, end; /* image range once loaded */
    volatile LONG faults;
    BOOL framework; /* a framework: its faults are recorded, never acted on (it may expect them) */
} Mod;

static Mod g_mods[MAX_MODS];
static int g_count;
static Mod g_extra_mods[MAX_MODS]; /* modules found inside mods\ that a framework loaded */
static volatile LONG g_extra;
static void image_range(HMODULE h, Mod *m);
static wchar_t g_state[MAX_PATH]; /* ...\mods\.keystone */
static CRITICAL_SECTION g_io;

typedef LONG(NTAPI *NtQueryInformationThread_t)(HANDLE, int, PVOID, ULONG, PULONG);
static NtQueryInformationThread_t g_ntqit;

/* ---------- small file helpers (no CRT file handles: safe inside handlers) ---------- */

static void now_iso(char *buf, size_t n) {
    SYSTEMTIME t;
    GetSystemTime(&t);
    _snprintf_s(buf, n, _TRUNCATE, "%04u-%02u-%02uT%02u:%02u:%02u.%03uZ", t.wYear, t.wMonth, t.wDay,
                t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
}

static void write_file(const wchar_t *path, const char *text, BOOL append) {
    HANDLE h = CreateFileW(path, append ? FILE_APPEND_DATA : GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           NULL, append ? OPEN_ALWAYS : CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    if (h == INVALID_HANDLE_VALUE) return;
    DWORD w;
    WriteFile(h, text, (DWORD)strlen(text), &w, NULL);
    FlushFileBuffers(h);
    CloseHandle(h);
}

static void state_path(wchar_t *out, const wchar_t *rel) { _snwprintf_s(out, MAX_PATH, _TRUNCATE, L"%s\\%s", g_state, rel); }

/* One log line: "<time> <LEVEL> <who> <stage> <message>", to logs\<who>.log and logs\keystone.log. */
static void klog(const char *level, const wchar_t *who, const char *stage, const char *fmt, ...) {
    char msg[1024], line[1400], ts[32], whoa[ID_LEN];
    va_list ap;
    va_start(ap, fmt);
    _vsnprintf_s(msg, sizeof msg, _TRUNCATE, fmt, ap);
    va_end(ap);
    now_iso(ts, sizeof ts);
    WideCharToMultiByte(CP_UTF8, 0, who, -1, whoa, sizeof whoa, NULL, NULL);
    _snprintf_s(line, sizeof line, _TRUNCATE, "%s %-5s %s %s %s\r\n", ts, level, whoa, stage, msg);
    EnterCriticalSection(&g_io);
    wchar_t p[MAX_PATH], rel[MAX_PATH];
    _snwprintf_s(rel, MAX_PATH, _TRUNCATE, L"logs\\%s.log", who);
    state_path(p, rel);
    write_file(p, line, TRUE);
    if (wcscmp(who, L"keystone") != 0) {
        state_path(p, L"logs\\keystone.log");
        write_file(p, line, TRUE);
    }
    LeaveCriticalSection(&g_io);
}

static void set_loading(const wchar_t *id, const char *stage) {
    char buf[512], ts[32], ida[ID_LEN] = "";
    now_iso(ts, sizeof ts);
    if (id) WideCharToMultiByte(CP_UTF8, 0, id, -1, ida, sizeof ida, NULL, NULL);
    if (id)
        _snprintf_s(buf, sizeof buf, _TRUNCATE, "{\"mod\":\"%s\",\"stage\":\"%s\",\"at\":\"%s\"}\r\n", ida, stage, ts);
    else
        _snprintf_s(buf, sizeof buf, _TRUNCATE, "{\"mod\":null,\"stage\":\"%s\",\"at\":\"%s\"}\r\n", stage, ts);
    wchar_t p[MAX_PATH];
    state_path(p, L"loading.json");
    write_file(p, buf, FALSE);
}

static void result(const wchar_t *id, const char *state, const char *reason) {
    char line[700], ida[ID_LEN];
    WideCharToMultiByte(CP_UTF8, 0, id, -1, ida, sizeof ida, NULL, NULL);
    _snprintf_s(line, sizeof line, _TRUNCATE, "%s\t%s\t%s\r\n", ida, state, reason);
    wchar_t p[MAX_PATH];
    state_path(p, L"results.txt");
    EnterCriticalSection(&g_io);
    write_file(p, line, TRUE);
    LeaveCriticalSection(&g_io);
}

/* ---------- fault watch ---------- */

static Mod *mod_at(ULONG_PTR addr) {
    for (int i = 0; i < g_count; i++)
        if (g_mods[i].base && addr >= g_mods[i].base && addr < g_mods[i].end) return &g_mods[i];
    LONG extra = g_extra < MAX_MODS ? g_extra : MAX_MODS;
    for (LONG i = 0; i < extra; i++)
        if (g_extra_mods[i].base && addr >= g_extra_mods[i].base && addr < g_extra_mods[i].end) return &g_extra_mods[i];
    return NULL;
}

static const char *code_name(DWORD c) {
    switch (c) {
    case EXCEPTION_ACCESS_VIOLATION: return "access violation";
    case EXCEPTION_ILLEGAL_INSTRUCTION: return "illegal instruction";
    case EXCEPTION_PRIV_INSTRUCTION: return "privileged instruction";
    case EXCEPTION_INT_DIVIDE_BY_ZERO: return "divide by zero";
    case EXCEPTION_STACK_OVERFLOW: return "stack overflow";
    case EXCEPTION_IN_PAGE_ERROR: return "in-page error";
    default: return NULL;
    }
}

static void stop_this_thread(void) { ExitThread(0xDEAD); }

/* The mod that owns the code at `addr`: one the loader loaded, or else any module
 * loaded from inside mods\ (for example an .asi a framework loaded). Its id is the
 * first folder under mods\, or the file name for files Keystone handed to a
 * framework (<plugins>\<mod-id>.asi). */
static Mod *mod_for(ULONG_PTR addr) {
    Mod *m = mod_at(addr);
    if (m) return m;
    HMODULE h = NULL;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)addr, &h))
        return NULL;
    wchar_t path[MAX_PATH], root[MAX_PATH];
    if (!GetModuleFileNameW(h, path, MAX_PATH)) return NULL;
    wcscpy_s(root, MAX_PATH, g_state);
    *wcsrchr(root, L'\\') = 0; /* ...\mods */
    size_t n = wcslen(root);
    if (_wcsnicmp(path, root, n) != 0 || path[n] != L'\\') return NULL;
    wchar_t id[ID_LEN];
    const wchar_t *rel = path + n + 1;
    const wchar_t *file = wcsrchr(path, L'\\') + 1;
    if (wcsstr(rel, L"\\shvi\\plugins\\") && wcschr(file, L'.') != wcsrchr(file, L'.')) {
        wcsncpy_s(id, ID_LEN, file, _TRUNCATE); /* <author>.<name>.asi */
        *wcsrchr(id, L'.') = 0;
    } else {
        wcsncpy_s(id, ID_LEN, rel, _TRUNCATE);
        wchar_t *slash = wcschr(id, L'\\');
        if (!slash) return NULL;
        *slash = 0;
    }
    for (int i = 0; i < g_count; i++)
        if (wcscmp(g_mods[i].id, id) == 0 && !g_mods[i].base) {
            image_range(h, &g_mods[i]);
            return &g_mods[i];
        }
    LONG i = InterlockedIncrement(&g_extra) - 1;
    if (i >= MAX_MODS) return NULL;
    Mod *x = &g_extra_mods[i];
    wcscpy_s(x->id, ID_LEN, id);
    image_range(h, x);
    return x;
}

static LONG CALLBACK on_fault(PEXCEPTION_POINTERS ep) {
    DWORD code = ep->ExceptionRecord->ExceptionCode;
    const char *name = code_name(code);
    if (!name) return EXCEPTION_CONTINUE_SEARCH;
    Mod *m = mod_for((ULONG_PTR)ep->ExceptionRecord->ExceptionAddress);
    if (!m) return EXCEPTION_CONTINUE_SEARCH; /* not ours to judge */
    LONG n = InterlockedIncrement(&m->faults);
    if (n > 20) return EXCEPTION_CONTINUE_SEARCH; /* recorded enough */
    ULONG_PTR off = (ULONG_PTR)ep->ExceptionRecord->ExceptionAddress - m->base;

    /* Did the mod start this thread? Then stopping it cannot leave the game half-done. */
    ULONG_PTR start = 0;
    if (g_ntqit) g_ntqit(GetCurrentThread(), 9 /* ThreadQuerySetWin32StartAddress */, &start, sizeof start, NULL);
    BOOL own_thread = start && mod_for(start) == m && !m->framework;

    char ida[ID_LEN], line[400], ts[32];
    WideCharToMultiByte(CP_UTF8, 0, m->id, -1, ida, sizeof ida, NULL, NULL);
    now_iso(ts, sizeof ts);
    _snprintf_s(line, sizeof line, _TRUNCATE, "%s\t%s\t%s\t+0x%llx\t%s\r\n", ts, ida, name, (unsigned long long)off,
                own_thread ? "stopped-thread" : m->framework ? "framework" : "in-game-thread");
    wchar_t p[MAX_PATH];
    state_path(p, L"faults.txt");
    write_file(p, line, TRUE);
    if (n <= 5 && !m->framework)
        klog("ERROR", m->id, "run", "%s at %s+0x%llx in %s", name, ida, (unsigned long long)off,
             own_thread ? "a thread the mod started: that thread was stopped, the game keeps running"
                        : "a game thread: if the game closes now, this mod is the cause");

    if (own_thread && code != EXCEPTION_STACK_OVERFLOW) {
        result(m->id, "set-aside", name);
#ifdef _M_X64
        ep->ContextRecord->Rip = (DWORD64)(ULONG_PTR)stop_this_thread;
        ep->ContextRecord->Rsp = (ep->ContextRecord->Rsp & ~(DWORD64)0xF) - 8;
#endif
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

/* ---------- loading ---------- */

static int filter(DWORD code, DWORD *out) {
    *out = code;
    return EXCEPTION_EXECUTE_HANDLER;
}

static void image_range(HMODULE h, Mod *m) {
    BYTE *b = (BYTE *)h;
    IMAGE_DOS_HEADER *dos = (IMAGE_DOS_HEADER *)b;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(b + dos->e_lfanew);
    m->base = (ULONG_PTR)b;
    m->end = m->base + nt->OptionalHeader.SizeOfImage;
}

static void load_one(Mod *m, const wchar_t *path) {
    set_loading(m->id, "load");
    klog("INFO", m->id, "load", "loading");
    HMODULE h = NULL;
    DWORD exc = 0, err = 0;
    __try {
        h = LoadLibraryExW(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
        if (!h) err = GetLastError();
    } __except (filter(GetExceptionCode(), &exc)) {
        h = NULL;
    }
    if (exc) {
        const char *n = code_name(exc);
        klog("ERROR", m->id, "start", "crashed while starting (%s, 0x%08lx): set aside, the game goes on without it",
             n ? n : "exception", exc);
        result(m->id, "set-aside", n ? n : "exception while starting");
        HMODULE loaded = GetModuleHandleW(path); /* range for later faults, if it stayed mapped */
        if (loaded) image_range(loaded, m);
    } else if (!h) {
        const char *why = err == ERROR_MOD_NOT_FOUND ? "a file it needs is missing (Windows error 126)"
                        : err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND ? "its file is missing"
                        : err == ERROR_DLL_INIT_FAILED ? "it refused to start (its start-up failed)"
                        : err == ERROR_BAD_EXE_FORMAT ? "not a 64-bit Windows DLL"
                        : "Windows could not load it";
        klog("ERROR", m->id, "load", "%s (Windows error %lu): skipped", why, err);
        result(m->id, "broken", why);
    } else {
        image_range(h, m);
        klog("INFO", m->id, "start", "started");
        result(m->id, "ok", "");
    }
}

/* VISE's core (vise_core.dll) does nothing when it is loaded: its own stand-in
 * xinput1_4.dll starts it with vise_core_bootstrap(<its folder>) from a thread of
 * its own. VODKA refuses stand-in system DLLs, so Keystone does the same here: the
 * folder is the VISE mod's, which holds its plugins\, scripts\ and profiles\. */
typedef int(__cdecl *vise_bootstrap_t)(const wchar_t *root_dir);
typedef struct {
    Mod *m;
    vise_bootstrap_t fn;
    wchar_t root[MAX_PATH];
} ViseStart;

static DWORD WINAPI vise_thread(LPVOID arg) {
    ViseStart *v = (ViseStart *)arg;
    int ok = 0;
    DWORD exc = 0;
    __try {
        ok = v->fn(v->root);
    } __except (filter(GetExceptionCode(), &exc)) {
        ok = 0;
    }
    if (exc) {
        const char *n = code_name(exc);
        klog("ERROR", v->m->id, "start", "VISE crashed while starting (%s, 0x%08lx)", n ? n : "exception", exc);
    } else if (!ok) {
        klog("ERROR", v->m->id, "start", "VISE refused to start: see vise.log in its folder");
    } else {
        klog("INFO", v->m->id, "start", "VISE started (it waits for the game, then loads its plugins and scripts)");
    }
    HeapFree(GetProcessHeap(), 0, v);
    return 0;
}

static void start_vise(Mod *m, const wchar_t *path) {
    HMODULE h = GetModuleHandleW(path);
    vise_bootstrap_t fn = h ? (vise_bootstrap_t)(void *)GetProcAddress(h, "vise_core_bootstrap") : NULL;
    if (!fn) {
        klog("ERROR", m->id, "start", "no vise_core_bootstrap in its DLL: is the entry vise_core.dll?");
        return;
    }
    ViseStart *v = (ViseStart *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *v);
    if (!v) return;
    v->m = m;
    v->fn = fn;
    wcsncpy_s(v->root, MAX_PATH, path, _TRUNCATE);
    wchar_t *slash = wcsrchr(v->root, L'\\');
    if (slash) *slash = 0;
    /* Not under the loader lock: started from a thread of its own, as VISE's stand-in does. */
    HANDLE t = CreateThread(NULL, 0, vise_thread, v, 0, NULL);
    if (t) CloseHandle(t);
    else HeapFree(GetProcessHeap(), 0, v);
}

/* A port may find two copies of this DLL (boot\ and its own mods folder): only the
 * first one in a process works. By process id, since child processes inherit it. */
static BOOL already_booted(void) {
    wchar_t pid[16], was[16];
    _snwprintf_s(pid, _countof(pid), _TRUNCATE, L"%lu", GetCurrentProcessId());
    DWORD n = GetEnvironmentVariableW(L"KEYSTONE_LOADED", was, _countof(was));
    if (n && n < _countof(was) && wcscmp(was, pid) == 0) return TRUE;
    SetEnvironmentVariableW(L"KEYSTONE_LOADED", pid);
    return FALSE;
}

static void boot(HMODULE self) {
    wchar_t dir[MAX_PATH], own_list[MAX_PATH];
    DWORD len = GetEnvironmentVariableW(L"KEYSTONE_BOOT", dir, MAX_PATH); /* ...\mods\.keystone\boot */
    if (!len || len >= MAX_PATH || !wcschr(dir, L'\\')) {
        GetModuleFileNameW(self, dir, MAX_PATH);
        *wcsrchr(dir, L'\\') = 0;
        /* A copy in a port's mods folder, started without Keystone: leave everything alone. */
        _snwprintf_s(own_list, MAX_PATH, _TRUNCATE, L"%s\\boot.txt", dir);
        if (GetFileAttributesW(own_list) == INVALID_FILE_ATTRIBUTES) return;
    }
    if (already_booted()) return;
    wcscpy_s(g_state, MAX_PATH, dir);
    *wcsrchr(g_state, L'\\') = 0; /* ...\mods\.keystone */
    wchar_t p[MAX_PATH];
    state_path(p, L"logs");
    CreateDirectoryW(p, NULL);
    state_path(p, L"results.txt");
    DeleteFileW(p);

    g_ntqit = (NtQueryInformationThread_t)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationThread");
    AddVectoredExceptionHandler(1, on_fault);

    wchar_t exe[MAX_PATH];
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    char exea[MAX_PATH];
    WideCharToMultiByte(CP_UTF8, 0, wcsrchr(exe, L'\\') + 1, -1, exea, sizeof exea, NULL, NULL);
    klog("INFO", L"keystone", "load", "keystone-loader 0.3 in %s", exea);

    wchar_t list[MAX_PATH];
    _snwprintf_s(list, MAX_PATH, _TRUNCATE, L"%s\\boot.txt", dir);
    FILE *f = NULL;
    if (_wfopen_s(&f, list, L"rt, ccs=UTF-8") || !f) {
        klog("WARN", L"keystone", "load", "no boot.txt: nothing to load");
        return;
    }
    wchar_t line[MAX_PATH + ID_LEN + 4];
    while (g_count < MAX_MODS && fgetws(line, _countof(line), f)) {
        line[wcscspn(line, L"\r\n")] = 0;
        wchar_t *tab = wcschr(line, L'\t');
        if (!tab || line[0] == L'#') continue;
        *tab = 0;
        wchar_t *flags = wcschr(tab + 1, L'\t');
        if (flags) *flags++ = 0;
        Mod *m = &g_mods[g_count++];
        wcsncpy_s(m->id, ID_LEN, line, _TRUNCATE);
        m->framework = flags && wcsstr(flags, L"framework") != NULL;
        load_one(m, tab + 1);
        if (flags && wcsstr(flags, L"vise") && m->base) start_vise(m, tab + 1);
    }
    fclose(f);
    set_loading(NULL, "running");
    klog("INFO", L"keystone", "load", "%d mod(s) handled; the game starts", g_count);
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        InitializeCriticalSection(&g_io);
        boot(self);
    }
    return TRUE;
}
