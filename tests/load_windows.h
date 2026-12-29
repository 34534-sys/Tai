// The functions of Windows that programs made by Tai ask for, written with those of the Mac, for
// load.c. They take their values as Windows gives them, and stop at values that it would refuse.
#define WINDOWS __attribute__((ms_abi))
__asm__(".linker_option \"-lsqlite3\"");
#include <sys/ioctl.h>
typedef uint16_t wide;
typedef long long word;
extern int sqlite3_set_authorizer(void *, int (*)(void *, int, const char *, const char *, const char *, const char *), void *);
static _Thread_local unsigned w_last;
// Numbers of Windows for those of the Mac.
static int w_failed(void) {
    static const int all[][2] = {{ENOENT, 2}, {EACCES, 5}, {EPERM, 5}, {EEXIST, 183}, {ENOTDIR, 267}, {ENAMETOOLONG, 206}, {EXDEV, 17}, {EROFS, 19}, {ENOTEMPTY, 145}, {EPIPE, 232}, {EADDRINUSE, 10048}, {EAGAIN, 10060}, {ECONNRESET, 10054}, {ENOTCONN, 10057}, {EBADF, 6}, {EINVAL, 87}};
    w_last = 31;
    for (int i = 0; i < sizeof all / sizeof *all; i++) if (all[i][0] == errno) w_last = all[i][1];
    return 0;
}
// ---- Text ----
static int w_units(const char *from, size_t bytes, wide *to) {
    int n = 0;
    for (size_t i = 0; i < bytes;) {
        uint8_t a = from[i];
        int more = a < 128 ? 0 : a < 0xe0 ? 1 : a < 0xf0 ? 2 : 3;
        uint32_t x = more == 0 ? a : a & (0x3f >> more);
        if ((a >= 128 && a < 0xc2) || i + more >= bytes + (more == 0)) { if (to) to[n] = 0xfffd; n++; i++; continue; }
        for (int k = 1; k <= more; k++) x = x << 6 | (from[i + k] & 63);
        i += more + 1;
        if (x > 0xffff) {
            if (to) { to[n] = 0xd7c0 + (x >> 10); to[n + 1] = 0xdc00 + (x & 1023); }
            n += 2;
        } else { if (to) to[n] = x; n++; }
    }
    return n;
}
static int w_bytes(const wide *from, size_t units, char *to, int strict) {
    int n = 0;
    for (size_t i = 0; i < units; i++) {
        uint32_t x = from[i];
        if (x >= 0xd800 && x < 0xdc00 && i + 1 < units && from[i + 1] >> 10 == 0x37) x = 0x10000 + ((x - 0xd800) << 10) + (from[++i] - 0xdc00);
        else if (x >> 11 == 0x1b) { if (strict) return 0; x = 0xfffd; }
        char b[4];
        int k = x < 128 ? 1 : x < 2048 ? 2 : x < 65536 ? 3 : 4;
        if (k == 1) b[0] = x;
        else for (int j = k - 1, y = x; j >= 0; j--, y >>= 6) b[j] = j ? 128 | (y & 63) : (0xf00 >> k) | y;
        if (to) memcpy(to + n, b, k);
        n += k;
    }
    return n;
}
static size_t w_length(const wide *t) { size_t n = 0; while (t[n]) n++; return n; }
static wide *w_new(const char *t) {
    wide *out = malloc(2 * strlen(t) + 2);
    out[w_units(t, strlen(t), out)] = 0;
    return out;
}
static char *w_text(const wide *t) {
    char *out = malloc(3 * w_length(t) + 1);
    out[w_bytes(t, w_length(t), out, 0)] = 0;
    return out;
}
WINDOWS static int MultiByteToWideChar(unsigned page, unsigned how, const char *from, int count, wide *to, int room) {
    CHECK(page == 65001 && how == 0 && count);
    size_t bytes = count < 0 ? strlen(from) + 1 : count;
    int n = w_units(from, bytes, 0);
    if (room) { CHECK(n <= room); w_units(from, bytes, to); }
    return n;
}
WINDOWS static int WideCharToMultiByte(unsigned page, unsigned how, const wide *from, int count, char *to, int room, void *a, void *b) {
    CHECK(page == 65001 && (how == 0 || how == 128) && count && !a && !b);
    size_t units = count < 0 ? w_length(from) + 1 : count;
    int n = w_bytes(from, units, 0, how);
    if (room) { CHECK(n <= room); w_bytes(from, units, to, how); }
    if (!n) w_last = 1113;
    return n;
}
static int w_share(const char *t) {
    if (!strncmp(t, "UNC\\server\\share\\", 17)) return 16;
    return strlen(t) > 14 && strchr("/\\", t[0]) && strchr("/\\", t[1]) && !strncmp(t + 2, "server", 6) && !strncmp(t + 9, "share", 5) ? 14 : 0;
}
// `/` and `\` are the same, but not in names that start with `\\?\`.
static char *w_path(const wide *name) {
    char *t = w_text(name), *at = t;
    if (!strncmp(t, "\\\\?\\", 4)) { CHECK(!strchr(t, '/') && !strstr(t, "\\..\\")); at += 4; }
    if (!strcmp(at, "NUL")) { free(t); return strdup("/dev/null"); }
    // `C:a` starts from the current folder of that disk. The one other computer has the same files.
    if (!strncmp(at, "C:", 2)) { at += 2; CHECK(at == t + 2 || *at == '\\'); if (!*at) at = "."; }
    else at += w_share(at);
    char *out = strdup(at);
    free(t);
    for (char *p = out; *p; p++) if (*p == '\\') *p = '/';
    return out;
}
// A name longer than this has to be a whole one that starts with `\\?\`.
static int w_too_long(const wide *name) {
    int whole = name[0] == '\\' && name[1] == '\\' && name[2] == '?';
    if (whole || w_length(name) < 260) return 0;
    w_last = 3;
    return 1;
}
static wide *w_from(const char *start, const char *path) {
    char all[5000];
    snprintf(all, sizeof all, "%s%s", start, path);
    for (char *p = all; *p; p++) if (*p == '/') *p = '\\';
    return w_new(all);
}
static wide *w_full(const char *path) { return w_from("\\\\?\\C:", path); }
static wide *w_shared(const char *path) { return w_from("\\\\?\\UNC\\server\\share", path); }
// The whole name, with `.` and `..` taken out of the text and not looked up. `C:\a` is `/a` here.
WINDOWS static unsigned GetFullPathNameW(const wide *name, unsigned room, wide *to, void *none) {
    CHECK(!none && (room || !to));
    char *t = w_text(name), all[70000] = "", out[70000], *start = out;
    for (char *p = t; *p; p++) if (*p == '/') *p = '\\';
    CHECK(strlen(t) < 60000);
    if (!strcasecmp(t, "NUL")) strcpy(out, "\\\\.\\NUL");
    else {
        int share = w_share(t), disk = !strncmp(t, "C:", 2);
        char *rest = t + (share ? share : disk ? 2 : 0);
        if (*rest != '\\') { CHECK(getcwd(all, 5000)); strcat(all, "\\"); }
        strcat(all, rest);
        for (char *p = all; *p; p++) if (*p == '/') *p = '\\';
        size_t n = strlen(all);
        int folder = n && all[n - 1] == '\\';
        start += sprintf(out, "%s", share ? "\\\\server\\share" : "C:");
        char *end = start, *kept;
        for (char *part = strtok_r(all, "\\", &kept); part; part = strtok_r(0, "\\", &kept)) {
            if (!strcmp(part, ".")) continue;
            if (!strcmp(part, "..")) { while (end > start && *--end != '\\') {} *end = 0; continue; }
            end += sprintf(end, "\\%s", part);
        }
        if (folder || end == start) strcpy(end, "\\");
    }
    free(t);
    wide *got = w_new(out);
    unsigned n = w_length(got);
    if (room > n) memcpy(to, got, 2 * n + 2); else n++;
    free(got);
    return n;
}
// ---- What a handle stands for ----
struct thing { struct rusage used; int kind, share, file, process, status, done, follows, passes; pthread_t thread; DIR *folder; char *path; };
enum { NOTHING, FILE_, PLACE, FOLDER, PROCESS, THREAD };
static struct thing *things[4096];
static void *windows_name(const char *owner, const char *name);
static pthread_mutex_t w_lock = PTHREAD_MUTEX_INITIALIZER;
static word w_handle(struct thing x) {
    pthread_mutex_lock(&w_lock);
    int i = 8;
    while (things[i]) { i++; CHECK(i < 4096); }
    things[i] = malloc(sizeof x);
    *things[i] = x;
    pthread_mutex_unlock(&w_lock);
    // One for FindFirstFileW is an address, in which bit 31 may well be set.
    return (x.kind == FOLDER ? 0x1f300000000 | 0x80000000 : 0) + 0x1000 + i * 4;
}
static struct thing *w_thing(word x, int kind) {
    if (kind == FOLDER) { CHECK(x >> 31 == (0x1f300000000 | 0x80000000) >> 31); x &= 0x7fffffff; }
    CHECK(x >= 0x1000 && x < 0x1000 + 4096 * 4 && x % 4 == 0);
    struct thing *out = things[(x - 0x1000) / 4];
    CHECK(out && (!kind || out->kind == kind));
    return out;
}
WINDOWS static word GetStdHandle(int x) {
    CHECK(x <= -10 && x >= -12);
    int i = -10 - x;
    if (!things[i]) {
        struct thing own = {.kind = FILE_, .file = i};
        things[i] = malloc(sizeof own);
        *things[i] = own;
    }
    return 0x1000 + i * 4;
}
WINDOWS static int CloseHandle(word x) {
    struct thing *own = w_thing(x, 0);
    CHECK(x >= 0x1000 + 32 && own->kind != FOLDER);
    if (own->kind == FILE_) close(own->file);
    if (own->kind == THREAD && !own->done) pthread_detach(own->thread);
    free(own->path);
    things[(x - 0x1000) / 4] = 0;
    free(own);
    return 1;
}
WINDOWS static int SetHandleInformation(word x, unsigned mask, unsigned flags) {
    CHECK(mask == 1 && flags < 2);
    if (x < 0x100000) w_thing(x, FILE_)->passes = flags;
    return 1;
}
WINDOWS static int DuplicateHandle(word from, word x, word to, word *out, unsigned may, int passes, unsigned how) {
    CHECK(from == -1 && to == -1 && passes == 1 && how == 2);
    struct thing own = {.kind = FILE_, .file = fcntl(w_thing(x, FILE_)->file, F_DUPFD_CLOEXEC, 3)};
    if (own.file < 0) return w_failed();
    own.passes = 1;
    *out = w_handle(own);
    return 1;
}
// ---- Files ----
WINDOWS static word CreateFileW(const wide *name, unsigned may, unsigned share, void *none, unsigned how, unsigned flags, void *no) {
    CHECK(share == 7 && !none && !no);
    if (w_too_long(name)) return -1;
    char *path = w_path(name);
    struct thing own = {.kind = FILE_};
    struct stat s;
    int follows = !(flags & 0x00200000), got;
    if (!may) {
        CHECK(how == 3 && flags & 0x02000000);
        got = follows ? stat(path, &s) : lstat(path, &s);
        own.kind = PLACE;
        own.follows = follows;
        own.path = path;
        char *t = w_text(name);
        own.share = w_share(strncmp(t, "\\\\?\\", 4) ? t : t + 4);
        free(t);
    } else {
        CHECK((how == 1 && (flags | 0x00200000) == 0x00200080) || (how == 3 && flags == 128));
        // The top folder of a disk is no path to a file, others are not permitted.
        size_t end = w_length(name);
        int top = end && name[end - 1] == '\\';
        // Without the flag a new file is made where a link leads.
        int through = how == 1 && follows && !lstat(path, &s) && S_ISLNK(s.st_mode) && stat(path, &s);
        if (how == 3 && !stat(path, &s) && S_ISDIR(s.st_mode)) { errno = top ? ENOENT : EACCES; got = -1; }
        else got = own.file = open(path, (how == 1 ? O_CREAT | (through ? 0 : O_EXCL) : 0) | (may == 0xc0000000 ? O_RDWR : may == 0x40000000 ? O_WRONLY : O_RDONLY) | O_CLOEXEC, 0666);
        free(path);
    }
    if (got < 0) { w_failed(); if (how == 1 && w_last == 183) w_last = 80; return -1; }
    // Whoever has a file open keeps others from putting another in its place.
    if (may) flock(got, LOCK_SH | LOCK_NB);
    return w_handle(own);
}
static unsigned w_marks(const struct stat *s) { return (S_ISDIR(s->st_mode) ? 16 : 32) | (s->st_mode & 0222 ? 0 : 1) | (S_ISLNK(s->st_mode) ? 0x400 : 0); }
static struct stat w_about(word x) {
    struct thing *own = w_thing(x, PLACE);
    struct stat s;
    CHECK(!(own->follows ? stat(own->path, &s) : lstat(own->path, &s)));
    return s;
}
WINDOWS static int GetFileInformationByHandle(word x, uint32_t *out) {
    struct stat s = w_about(x);
    // A device is no file.
    if (!S_ISREG(s.st_mode) && !S_ISDIR(s.st_mode) && !S_ISLNK(s.st_mode)) { w_last = 1; return 0; }
    memset(out, 0xa5, 52);
    out[0] = w_marks(&s);
    out[8] = s.st_size >> 32;
    out[9] = s.st_size;
    return 1;
}
WINDOWS static int GetFileInformationByHandleEx(word x, int what, uint32_t *out, unsigned size) {
    CHECK(what == 9 && size == 8);
    struct stat s = w_about(x);
    out[0] = w_marks(&s);
    out[1] = S_ISLNK(s.st_mode) ? 0xa000000c : 0;
    return 1;
}
WINDOWS static unsigned GetFinalPathNameByHandleW(word x, wide *to, unsigned room, unsigned how) {
    char *real = realpath(w_thing(x, PLACE)->path, 0);
    CHECK(real && how == 0);
    wide *t = w_thing(x, PLACE)->share ? w_shared(real) : w_full(real);
    unsigned n = w_length(t);
    CHECK(n < room);
    memcpy(to, t, 2 * n + 2);
    free(t);
    free(real);
    return n;
}
#define ONE(name, call) \
    WINDOWS static int name(const wide *path) { \
        if (w_too_long(path)) return 0; \
        char *p = w_path(path); \
        int got = call(p); \
        free(p); \
        return got ? w_failed() : 1; \
    }
ONE(DeleteFileW, unlink)
ONE(RemoveDirectoryW, rmdir)
WINDOWS static int CreateDirectoryW(const wide *path, void *none) {
    CHECK(!none);
    if (w_too_long(path)) return 0;
    char *p = w_path(path);
    int got = mkdir(p, 0777);
    free(p);
    return got ? w_failed() : 1;
}
WINDOWS static int SetFileAttributesW(const wide *path, unsigned x) {
    CHECK(x == 128);
    char *p = w_path(path);
    struct stat s;
    int got = lstat(p, &s);
    if (!got && !S_ISLNK(s.st_mode)) chmod(p, s.st_mode | 0200);
    free(p);
    return got ? w_failed() : 1;
}
WINDOWS static int MoveFileExW(const wide *from, const wide *to, unsigned how) {
    CHECK(how < 2);
    char *a = w_path(from), *b = w_path(to);
    struct stat s;
    int got = 0;
    int old = how ? open(b, O_RDONLY | O_CLOEXEC) : -1;
    if (!how && !lstat(b, &s)) { errno = EEXIST; got = -1; }
    else if (old >= 0 && flock(old, LOCK_EX | LOCK_NB)) { errno = EACCES; got = -1; }
    else got = rename(a, b);
    if (old >= 0) close(old);
    free(a);
    free(b);
    return got ? w_failed() : 1;
}
WINDOWS static int CreateHardLinkW(const wide *to, const wide *from, void *none) {
    CHECK(!none);
    char *a = w_path(from), *b = w_path(to);
    int got = link(a, b);
    free(a);
    free(b);
    return got ? w_failed() : 1;
}
WINDOWS static int CopyFileW(const wide *from, const wide *to, int must_be_new) {
    CHECK(must_be_new == 1);
    char *a = w_path(from), *b = w_path(to), part[65536];
    struct stat s;
    int in = open(a, O_RDONLY | O_CLOEXEC), out = in < 0 || fstat(in, &s) ? -1 : open(b, O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    int fine = out >= 0;
    for (ssize_t n; fine && (n = read(in, part, sizeof part)) > 0;) fine = write(out, part, n) == n;
    if (!fine) w_failed();
    else fchmod(out, s.st_mode & 07777);
    close(in);
    close(out);
    free(a);
    free(b);
    return fine;
}
WINDOWS static int SetFilePointerEx(word x, word to, word *now, unsigned from) {
    CHECK(from < 3);
    off_t got = lseek(w_thing(x, FILE_)->file, to, from);
    if (got < 0) return w_failed();
    *now = got;
    return 1;
}
WINDOWS static int FlushFileBuffers(word x) { return fsync(w_thing(x, FILE_)->file) ? w_failed() : 1; }
WINDOWS static int ReadFile(word x, void *to, unsigned count, unsigned *done, void *none) {
    int file = w_thing(x, FILE_)->file;
    CHECK(!none);
    ssize_t got = read(file, to, count);
    struct stat s;
    *done = got < 0 ? 0 : got;
    if (got < 0) return w_failed();
    if (!got && count && !fstat(file, &s) && S_ISFIFO(s.st_mode)) { w_last = 109; return 0; }
    return 1;
}
WINDOWS static int WriteFile(word x, const void *from, unsigned count, unsigned *done, void *none) {
    CHECK(!none);
    ssize_t got = write(w_thing(x, FILE_)->file, from, count);
    *done = got < 0 ? 0 : got;
    return got < 0 ? w_failed() : 1;
}
// ---- A screen, which TAI_SCREEN makes of the files 0 to 2 ----
WINDOWS static int GetConsoleMode(word x, unsigned *mode) {
    int file = w_thing(x, FILE_)->file;
    if (file < 3 && getenv("TAI_SCREEN")) { *mode = 7; return 1; }
    w_last = 6;
    return 0;
}
WINDOWS static int WriteConsoleW(word x, const wide *from, unsigned units, unsigned *done, void *none) {
    CHECK(!none && units <= 8192 && from[units - 1] >> 10 != 0x36);
    char *t = malloc(units * 3);
    int n = w_bytes(from, units, t, 0);
    CHECK(write(w_thing(x, FILE_)->file, t, n) == n);
    free(t);
    *done = units;
    return 1;
}
WINDOWS static int ReadConsoleW(word x, wide *to, unsigned room, unsigned *done, void *none) {
    CHECK(!none && w_thing(x, FILE_)->file == 0);
    char line[8192];
    int n = 0;
    while (n < 8000 && read(0, line + n, 1) == 1) if (line[n++] == '\n') { line[n - 1] = '\r'; line[n++] = '\n'; break; }
    *done = w_units(line, n, to);
    CHECK(*done <= room);
    return 1;
}
// ---- Folders ----
static int w_entry(struct thing *own, uint8_t *out) {
    struct dirent *e;
    struct stat s;
    char path[5000];
    do { // One that another program removes just now is not there.
        e = readdir(own->folder);
        if (!e) { w_last = 18; return 0; }
        snprintf(path, sizeof path, "%s/%s", own->path, e->d_name);
    } while (lstat(path, &s));
    memset(out, 0xa5, 592);
    *(uint32_t *)out = w_marks(&s);
    wide *name = (wide *)(out + 44);
    name[w_units(e->d_name, strlen(e->d_name), name)] = 0;
    return 1;
}
WINDOWS static word FindFirstFileW(const wide *name, uint8_t *out) {
    struct thing own = {.kind = FOLDER};
    own.path = w_path(name);
    size_t n = strlen(own.path);
    CHECK(n > 1 && own.path[n - 1] == '*' && own.path[n - 2] == '/');
    own.path[n > 2 ? n - 2 : 1] = 0;
    own.folder = opendir(own.path);
    if (!own.folder || !w_entry(&own, out)) { w_failed(); return -1; }
    return w_handle(own);
}
WINDOWS static int FindNextFileW(word x, uint8_t *out) { return w_entry(w_thing(x, FOLDER), out); }
WINDOWS static int FindClose(word x) {
    struct thing *own = w_thing(x, FOLDER);
    closedir(own->folder);
    own->folder = 0;
    own->kind = PLACE;
    return CloseHandle(x & 0x7fffffff);
}
// ---- Programs ----
// The words of a line as the library of C takes them apart.
static char **w_words(const wide *line, int *count) {
    char *t = w_text(line), **out = calloc(strlen(t) + 2, sizeof *out);
    int n = 0;
    for (char *p = t; *p;) {
        while (*p == ' ' || *p == '\t') p++;
        if (!*p) break;
        char *to = out[n++] = malloc(strlen(p) + 1);
        for (int inside = 0; *p && (inside || (*p != ' ' && *p != '\t'));) {
            int slashes = 0;
            while (*p == '\\') { slashes++; p++; }
            int keep = *p == '"' ? slashes / 2 : slashes;
            while (keep--) *to++ = '\\';
            if (*p == '"') { if (slashes % 2) *to++ = '"'; else inside = !inside; p++; }
            else if (!slashes && *p) *to++ = *p++;
        }
        *to = 0;
    }
    free(t);
    *count = n;
    return out;
}
WINDOWS static wide *GetCommandLineW(void) {
    size_t room = 10;
    for (char **a = l_args; *a; a++) room += 2 * strlen(*a) + 4;
    char *line = calloc(room, 1), *to = line;
    for (char **a = l_args; *a; a++) {
        *to++ = '"';
        int slashes = 0;
        for (char *p = *a; *p; p++) {
            if (*p == '"') while (slashes-- >= 0) *to++ = '\\';
            slashes = *p == '\\' ? slashes + 1 : 0;
            *to++ = *p;
        }
        while (slashes-- > 0) *to++ = '\\';
        *to++ = '"';
        *to++ = ' ';
    }
    return w_new(line);
}
WINDOWS static wide **CommandLineToArgvW(const wide *line, int *count) {
    char **all = w_words(line, count);
    wide **out = calloc(*count + 1, sizeof *out);
    for (int i = 0; i < *count; i++) out[i] = w_new(all[i]);
    return out;
}
WINDOWS static void *LocalFree(void *at) { free(at); return 0; }
WINDOWS static unsigned GetEnvironmentVariableW(const wide *name, wide *to, unsigned room) {
    char *n = w_text(name), *found = getenv(n);
    if (!found) { free(n); w_last = 203; return 0; }
    char *t = strdup(found);
    if (!strcmp(n, "PATH")) for (char *p = t; *p; p++) if (*p == ':') *p = ';';
    free(n);
    wide *all = w_new(t);
    free(t);
    unsigned units = w_length(all);
    if (room <= units) return units + 1;
    memcpy(to, all, 2 * units + 2);
    free(all);
    return units;
}
WINDOWS static unsigned GetSystemDirectoryW(wide *to, unsigned room) {
    wide *t = w_new("C:\\Windows\\system32");
    memcpy(to, t, 2 * w_length(t) + 2);
    return w_length(t);
}
WINDOWS static unsigned SearchPathW(const wide *folders, const wide *name, const wide *ending, unsigned room, wide *to, void *none) {
    char *all = w_text(folders), *n = w_text(name), *end = w_text(ending);
    CHECK(!none && !strcmp(end, ".exe") && !strchr(n, '/'));
    for (char *part; (part = strsep(&all, ";"));) {
        char path[5000];
        if (!*part) continue;
        // On a Mac programs have no `.exe`.
        snprintf(path, sizeof path, "%s/%s", strncmp(part, "C:", 2) ? part : "/none", n);
        if (access(path, F_OK)) continue;
        wide *t = w_new(path);
        CHECK(w_length(t) < room);
        memcpy(to, t, 2 * w_length(t) + 2);
        return w_length(t);
    }
    w_last = 2;
    return 0;
}
WINDOWS static int CreateProcessW(const wide *app, wide *line, void *a, void *b, int inherits, unsigned flags, void *variables, void *folder, uint8_t *start, word *out) {
    CHECK(!a && !b && inherits == 1 && !flags && !variables && !folder);
    CHECK(*(uint32_t *)start == 104 && *(uint32_t *)(start + 60) == 0x100);
    int count, pid;
    char **args = w_words(line, &count), *path = w_path(app);
    posix_spawn_file_actions_t to;
    posix_spawnattr_t how;
    posix_spawn_file_actions_init(&to);
    posix_spawnattr_init(&how);
    sigset_t own = 4096;
    posix_spawnattr_setsigdefault(&how, &own);
    // Files that are not named do not go along.
    posix_spawnattr_setflags(&how, POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_CLOEXEC_DEFAULT);
    for (int i = 0; i < 3; i++) {
        word x = *(word *)(start + 80 + 8 * i);
        if (!x) continue;
        CHECK(w_thing(x, FILE_)->passes);
        posix_spawn_file_actions_adddup2(&to, w_thing(x, FILE_)->file, i);
    }
    int why = posix_spawn(&pid, path, &to, &how, args, environ);
    free(path);
    if (why) { errno = why; return w_failed(); }
    struct thing child = {.kind = PROCESS, .file = -1, .process = pid}, first = {.kind = PLACE};
    out[0] = w_handle(child);
    out[1] = w_handle(first);
    out[2] = pid;
    return 1;
}
WINDOWS static unsigned WaitForSingleObject(word x, unsigned time) {
    struct thing *own = w_thing(x, 0);
    CHECK(time == 0xffffffff && (own->kind == PROCESS || own->kind == THREAD));
    if (own->done) return 0;
    if (own->kind == THREAD) CHECK(!pthread_join(own->thread, 0));
    else while (wait4(own->process, &own->status, 0, &own->used) < 0) CHECK(errno == EINTR);
    own->done = 1;
    return 0;
}
WINDOWS static int GetExitCodeProcess(word x, unsigned *code) {
    struct thing *own = w_thing(x, PROCESS);
    CHECK(own->done);
    *code = WIFSIGNALED(own->status) ? 128 + WTERMSIG(own->status) : WEXITSTATUS(own->status);
    return 1;
}
WINDOWS static int TerminateProcess(word x, unsigned code) {
    if (x == -1) _exit(code);
    struct thing *own = w_thing(x, PROCESS);
    CHECK(code == 1);
    if (!own->done) kill(own->process, 9);
    return 1;
}
struct job { WINDOWS unsigned (*work)(void *); void *x; };
static void *w_begin(void *at) {
    struct job own = *(struct job *)at;
    free(at);
    own.work(own.x);
    return 0;
}
WINDOWS static word CreateThread(void *none, size_t stack, void *work, void *x, unsigned how, void *no) {
    CHECK(!none && !no && stack >= 0x800000 && how == 0x10000);
    struct job *own = malloc(sizeof *own);
    own->work = work;
    own->x = x;
    struct thing out = {.kind = THREAD};
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, stack);
    CHECK(!pthread_create(&out.thread, &a, w_begin, own));
    return w_handle(out);
}
WINDOWS static void ExitThread(unsigned x) { pthread_exit(0); }
WINDOWS static unsigned GetCurrentThreadId(void) { return pthread_mach_thread_np(pthread_self()); }
// A group whose programs end when this one does. On a Mac nothing does that.
WINDOWS static word CreateJobObjectW(void *a, void *b) { CHECK(!a && !b); struct thing own = {.kind = PLACE}; return w_handle(own); }
WINDOWS static int SetInformationJobObject(word x, int what, const uint32_t *in, unsigned size) {
    w_thing(x, PLACE);
    CHECK(what == 9 && size == 144 && in[4] == 0x3000);
    for (int i = 0; i < 36; i++) CHECK(i == 4 || !in[i]);
    return 1;
}
WINDOWS static int AssignProcessToJobObject(word group, word x) { w_thing(group, PLACE); w_thing(x, PROCESS); return 1; }
WINDOWS static int K32GetProcessMemoryInfo(word x, uint64_t *out, unsigned size) {
    struct rusage own;
    CHECK(size == 72 && (uint32_t)out[0] == 72);
    if (x == -1) getrusage(RUSAGE_SELF, &own);
    else { CHECK(w_thing(x, PROCESS)->done); own = w_thing(x, PROCESS)->used; }
    out[1] = own.ru_maxrss;
    return 1;
}
WINDOWS static int GetProcessTimes(word x, uint64_t *a, uint64_t *b, uint64_t *c, uint64_t *d) {
    struct thing *own = w_thing(x, PROCESS);
    CHECK(own->done);
    *a = *b = 1;
    *c = own->used.ru_stime.tv_sec * 10000000 + own->used.ru_stime.tv_usec * 10;
    *d = own->used.ru_utime.tv_sec * 10000000 + own->used.ru_utime.tv_usec * 10;
    return 1;
}
WINDOWS static unsigned GetModuleFileNameW(void *none, wide *to, unsigned room) {
    char all[5000];
    CHECK(!none);
    snprintf(all, sizeof all, "C:%s", l_self);
    for (char *p = all; *p; p++) if (*p == '/') *p = '\\';
    wide *t = w_new(all);
    CHECK(w_length(t) < room);
    memcpy(to, t, 2 * w_length(t) + 2);
    return w_length(t);
}
WINDOWS static uint16_t GetUserDefaultUILanguage(void) { return getenv("TAI_THAI_SYSTEM") ? 0x41e : 0x409; }
WINDOWS static int SetEnvironmentVariableW(const wide *name, const wide *value) { return !setenv(w_text(name), w_text(value), 1); }
WINDOWS static int PeekNamedPipe(word x, void *a, unsigned b, void *c, unsigned *count, void *d) {
    int n = 0;
    CHECK(!a && !b && !c && !d && !ioctl(w_thing(x, FILE_)->file, FIONREAD, &n));
    *count = n;
    return 1;
}
WINDOWS static int CreatePipe(word *from, word *to, void *none, unsigned size) {
    int two[2];
    CHECK(!none && !size);
    if (pipe(two)) return w_failed();
    fcntl(two[0], F_SETFD, FD_CLOEXEC);
    fcntl(two[1], F_SETFD, FD_CLOEXEC);
    struct thing a = {.kind = FILE_, .file = two[0]}, b = {.kind = FILE_, .file = two[1]};
    *from = w_handle(a);
    *to = w_handle(b);
    return 1;
}
WINDOWS static void AcquireSRWLockExclusive(uint64_t *at) { while (__atomic_exchange_n(at, 1, __ATOMIC_ACQUIRE)) usleep(1); }
WINDOWS static void ReleaseSRWLockExclusive(uint64_t *at) { CHECK(__atomic_exchange_n(at, 0, __ATOMIC_RELEASE) == 1); }
WINDOWS static unsigned GetActiveProcessorCount(uint16_t group) { CHECK(group == 0xffff); return sysconf(_SC_NPROCESSORS_ONLN); }
WINDOWS static unsigned GetCurrentProcessId(void) { return getpid(); }
WINDOWS static unsigned GetLastError(void) { return w_last; }
WINDOWS static void SetLastError(unsigned x) { w_last = x; }
WINDOWS static void ExitProcess(unsigned x) { fflush(stdout); _exit(x); }
WINDOWS static void Sleep(unsigned x) { usleep(x * 1000); }
WINDOWS static int QueryPerformanceFrequency(word *to) { *to = 10000000; return 1; }
WINDOWS static int QueryPerformanceCounter(word *to) { *to = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 100; return 1; }
WINDOWS static int BCryptGenRandom(void *none, void *to, unsigned count, unsigned how) {
    CHECK(!none && how == 2);
    arc4random_buf(to, count);
    return 0;
}
WINDOWS static unsigned FormatMessageW(unsigned how, void *none, unsigned code, unsigned language, wide *to, unsigned room, void *no) {
    char t[100];
    CHECK(how == 0x1200 && !none && !language && !no);
    snprintf(t, sizeof t, "Problem %u.\r\n", code);
    wide *own = w_new(t);
    CHECK(w_length(own) < room);
    memcpy(to, own, 2 * w_length(own) + 2);
    return w_length(own);
}
// ---- Memory ----
WINDOWS static void *VirtualAlloc(void *at, size_t size, unsigned how, unsigned may) {
    if (at) { // A part of what was only kept free.
        uint64_t from = (uint64_t)at / 16384 * 16384, end = ((uint64_t)at + size + 16383) / 16384 * 16384;
        CHECK(how == 0x1000 && may == 4);
        return mprotect((void *)from, end - from, PROT_READ | PROT_WRITE) ? 0 : (void *)from;
    }
    if (how == 0x2000) {
        CHECK(may == 1);
        // Windows gives a place that 65536 divides. Pages of 16384 must not hold code and what is written.
        void *kept = mmap(0, size + 65536, PROT_NONE, MAP_PRIVATE | MAP_ANON | MAP_NORESERVE, -1, 0);
        return kept == MAP_FAILED ? 0 : (void *)(((uint64_t)kept + 65535) / 65536 * 65536);
    }
    CHECK(how == 0x3000 && may == 4);
    void *out = mmap(0, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    return out == MAP_FAILED ? 0 : out;
}
WINDOWS static int VirtualFree(void *at, size_t size, unsigned how) {
    CHECK(how == 0x4000 && mmap(at, size, PROT_NONE, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1, 0) == at);
    return 1;
}
WINDOWS static int VirtualProtect(void *at, size_t size, unsigned may, unsigned *old) {
    CHECK((may == 1 || may == 0x20) && old && !mprotect(at, size, may == 1 ? PROT_NONE : PROT_READ | PROT_EXEC));
    *old = 4;
    return 1;
}
// ---- Network. A socket is not a file here ----
#define LINE 0x100000
static word w_line(int file) {
    int yes = 1;
    if (file < 0) { w_failed(); return -1; }
    setsockopt(file, SOL_SOCKET, SO_NOSIGPIPE, &yes, 4);
    fcntl(file, F_SETFD, FD_CLOEXEC);
    return LINE + file * 4;
}
static int w_file(word x) { CHECK(x >= LINE && x % 4 == 0); return (x - LINE) / 4; }
static int w_ready;
WINDOWS static int WSAStartup(uint16_t version, uint8_t *out) { CHECK(version == 0x202); memset(out, 0xa5, 408); w_ready = 1; return 0; }
WINDOWS static int WSAGetLastError(void) { return w_last; }
WINDOWS static word w_socket(int a, int b, int c) { CHECK(w_ready && a == 2 && b == 1 && !c); return w_line(socket(a, b, c)); }
WINDOWS static int w_bind(word x, const uint8_t *at, int size) { return l_bind(w_file(x), at, size) ? w_failed() - 1 : 0; }
WINDOWS static int w_listen(word x, int most) { return listen(w_file(x), most) ? w_failed() - 1 : 0; }
WINDOWS static word w_accept(word x, void *a, void *b) { CHECK(!a && !b); return w_line(accept(w_file(x), 0, 0)); }
WINDOWS static int w_name(word x, uint8_t *at, unsigned *size) { return l_sockname(w_file(x), at, size) ? w_failed() - 1 : 0; }
WINDOWS static int w_shutdown(word x, int how) { return shutdown(w_file(x), how) ? w_failed() - 1 : 0; }
WINDOWS static int w_receive(word x, void *to, int count, int how) {
    CHECK(!how && count >= 0);
    ssize_t got = recv(w_file(x), to, count, 0);
    return got < 0 ? w_failed() - 1 : got;
}
WINDOWS static int w_send(word x, const void *from, int count, int how) {
    CHECK(!how && count >= 0);
    ssize_t got = send(w_file(x), from, count, 0);
    return got < 0 ? w_failed() - 1 : got;
}
WINDOWS static int w_option(word x, int level, int name, const unsigned *value, int size) {
    CHECK(level == 0xffff && (name == 0x1005 || name == 0x1006) && size == 4 && *value);
    struct timeval t = {*value / 1000, *value % 1000 * 1000};
    return setsockopt(w_file(x), SOL_SOCKET, name == 0x1005 ? SO_SNDTIMEO : SO_RCVTIMEO, &t, sizeof t) ? w_failed() - 1 : 0;
}
WINDOWS static int closesocket(word x) { return close(w_file(x)); }
WINDOWS static int WSAPoll(uint8_t *all, unsigned count, int time) {
    CHECK(count == 1 && *(uint16_t *)(all + 8) == 0x100);
    struct pollfd p = {w_file(*(word *)all), POLLIN};
    return poll(&p, 1, time);
}
// ---- C ----
WINDOWS static void *w_malloc(size_t n) { return malloc(n); }
WINDOWS static void *w_realloc(void *at, size_t n) { return realloc(at, n); }
WINDOWS static void w_free(void *at) { free(at); }
WINDOWS static void *w_memset(void *at, int x, size_t n) { return memset(at, x, n); }
WINDOWS static void *w_memmove(void *to, const void *from, size_t n) { return memmove(to, from, n); }
WINDOWS static void *w_memchr(const void *at, int x, size_t n) { return memchr(at, x, n); }
WINDOWS static int w_memcmp(const void *a, const void *b, size_t n) { return memcmp(a, b, n); }
WINDOWS static size_t w_strlen(const char *t) { return strlen(t); }
WINDOWS static double w_strtod(const char *t, char **end) { return strtod(t, end); }
WINDOWS static long long w_abs(long long x) { return x < 0 ? -x : x; }
#define MATH(X) X(sin) X(cos) X(tan) X(exp) X(log) X(log2) X(log10) X(tanh) X(sinh) X(cosh) X(asin) X(acos) X(atan) X(floor) X(ceil) X(round) X(trunc)
#define ONE_REAL(f) WINDOWS static double w_##f(double x) { return f(x); }
MATH(ONE_REAL)
WINDOWS static double w_pow(double x, double y) { return pow(x, y); }
WINDOWS static double w_fmod(double x, double y) { return fmod(x, y); }
WINDOWS static double w_atan2(double x, double y) { return atan2(x, y); }
// ---- SQLite of the Mac ----
#define FIVE(X) X(open) X(close_v2) X(errmsg) X(prepare_v2) X(finalize) X(reset) X(step) X(clear_bindings) X(stmt_readonly) X(changes) X(total_changes) \
    X(column_count) X(column_name) X(column_type) X(column_text) X(column_bytes) X(column_int64) X(bind_parameter_count) X(bind_null) X(bind_int64) X(bind_text)
#define ONE_SQL(f) extern word sqlite3_##f(word, word, word, word, word); WINDOWS static word w_sql_##f(word a, word b, word c, word d, word e) { return sqlite3_##f(a, b, c, d, e); }
FIVE(ONE_SQL)
extern double sqlite3_column_double(void *, int);
extern int sqlite3_bind_double(void *, int, double);
WINDOWS static double w_sql_column_double(void *a, int b) { return sqlite3_column_double(a, b); }
WINDOWS static int w_sql_bind_double(void *a, int b, double c) { return sqlite3_bind_double(a, b, c); }
static WINDOWS int (*w_judge)(void *, int, const char *, const char *, const char *, const char *);
static int w_judged(void *x, int what, const char *a, const char *b, const char *c, const char *d) { return w_judge(x, what, a, b, c, d); }
WINDOWS static int w_sql_set_authorizer(void *db, void *judge, void *x) {
    w_judge = judge;
    return sqlite3_set_authorizer(db, judge ? w_judged : 0, x);
}
WINDOWS static char *w_library(const wide *name, void *none, unsigned how) { CHECK(!none && how == 0x800); return w_text(name); }
WINDOWS static void *w_found(const char *owner, const char *name) { return windows_name(owner, name); }
#define K(f) {"KERNEL32.dll", #f, f},
#define U(f) {"ucrtbase.dll", #f, w_##f},
#define Q(f) {"winsqlite3.dll", "sqlite3_" #f, w_sql_##f},
static struct { const char *owner, *name; void *at; } windows_own[] = {
    K(MultiByteToWideChar) K(WideCharToMultiByte) K(GetStdHandle) K(CloseHandle) K(SetHandleInformation) K(DuplicateHandle) K(CreateFileW)
    K(GetFileInformationByHandle) K(GetFileInformationByHandleEx) K(GetFinalPathNameByHandleW) K(GetFullPathNameW) K(DeleteFileW) K(RemoveDirectoryW) K(CreateDirectoryW)
    K(MoveFileExW) K(CreateHardLinkW) K(CopyFileW) K(SetFilePointerEx) K(FlushFileBuffers) K(ReadFile) K(WriteFile) K(GetConsoleMode) K(WriteConsoleW)
    K(ReadConsoleW) K(FindFirstFileW) K(FindNextFileW) K(FindClose) K(GetCommandLineW) K(LocalFree) K(GetEnvironmentVariableW) K(GetSystemDirectoryW)
    K(SearchPathW) K(CreateProcessW) K(WaitForSingleObject) K(GetExitCodeProcess) K(TerminateProcess) K(CreateThread) K(CreatePipe)
    K(AcquireSRWLockExclusive) K(ReleaseSRWLockExclusive) K(GetActiveProcessorCount) K(GetCurrentProcessId) K(GetLastError) K(SetLastError)
    K(ExitProcess) K(Sleep) K(QueryPerformanceFrequency) K(QueryPerformanceCounter) K(FormatMessageW) K(VirtualAlloc) K(VirtualFree) K(VirtualProtect)
    K(ExitThread) K(GetCurrentThreadId) K(CreateJobObjectW) K(SetInformationJobObject) K(AssignProcessToJobObject) K(K32GetProcessMemoryInfo) K(GetProcessTimes)
    K(GetModuleFileNameW) K(GetUserDefaultUILanguage) K(SetEnvironmentVariableW) K(PeekNamedPipe) K(SetFileAttributesW)
    {"KERNEL32.dll", "LoadLibraryExW", w_library}, {"KERNEL32.dll", "GetProcAddress", w_found},
    {"SHELL32.dll", "CommandLineToArgvW", CommandLineToArgvW}, {"bcrypt.dll", "BCryptGenRandom", BCryptGenRandom},
    {"WS2_32.dll", "WSAStartup", WSAStartup}, {"WS2_32.dll", "WSAGetLastError", WSAGetLastError}, {"WS2_32.dll", "WSAPoll", WSAPoll},
    {"WS2_32.dll", "socket", w_socket}, {"WS2_32.dll", "bind", w_bind}, {"WS2_32.dll", "listen", w_listen}, {"WS2_32.dll", "accept", w_accept},
    {"WS2_32.dll", "getsockname", w_name}, {"WS2_32.dll", "setsockopt", w_option}, {"WS2_32.dll", "shutdown", w_shutdown},
    {"WS2_32.dll", "closesocket", closesocket}, {"WS2_32.dll", "recv", w_receive}, {"WS2_32.dll", "send", w_send},
    U(malloc) U(realloc) U(free) U(memset) U(memmove) U(memchr) U(memcmp) U(strlen) U(strtod) {"ucrtbase.dll", "_abs64", w_abs},
    MATH(U) U(pow) U(fmod) U(atan2) FIVE(Q) Q(column_double) Q(bind_double) Q(set_authorizer)};
static void *windows_name(const char *owner, const char *name) {
    for (int i = 0; i < sizeof windows_own / sizeof *windows_own; i++)
        if (!strcmp(windows_own[i].owner, owner) && !strcmp(windows_own[i].name, name)) return windows_own[i].at;
    fprintf(stderr, "not a function of Windows that load.c knows: %s:%s\n", owner, name);
    return 0;
}
