// What Linux (glibc) does otherwise than a Mac, for load.c: other numbers, other layouts, and
// more room for its own things. A name that is not here stops the program, so that nothing goes
// on by accident of being right on a Mac only.
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <libkern/OSCacheControl.h>
#include <setjmp.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
extern char **environ;
static const int numbers[][2] = {{EAGAIN, 11}, {EDEADLK, 35}, {ENAMETOOLONG, 36}, {ENOTEMPTY, 39}, {ELOOP, 40}, {EADDRINUSE, 98}, {EADDRNOTAVAIL, 99}, {ECONNRESET, 104}, {ENOTCONN, 107}, {ETIMEDOUT, 110}, {ECONNREFUSED, 111}};
static int *l_errno(void) {
    static _Thread_local int out;
    out = errno;
    for (int i = 0; i < sizeof numbers / sizeof *numbers; i++) if (numbers[i][0] == errno) { out = numbers[i][1]; break; }
    return &out;
}
static char *l_strerror(int x) {
    for (int i = 0; i < sizeof numbers / sizeof *numbers; i++) if (numbers[i][1] == x) return strerror(numbers[i][0]);
    CHECK(x >= 0 && x < 35);
    return strerror(x);
}
static char **l_args;
static const char *l_self;
static int l_open(const char *path, int how) {
    CHECK(how == 0x80000);
    char text[65536], *to = text;
    if (!strcmp(path, "/proc/self/cmdline")) for (char **a = l_args; *a; a++) to = stpcpy(to, *a) + 1;
    else if (!strcmp(path, "/proc/cpuinfo")) to = stpcpy(to, "flags\t\t: fpu fma4 sse2\n");
    else if (!strcmp(path, "/proc/self/status")) {
        struct rusage u;
        getrusage(RUSAGE_SELF, &u);
        to += sprintf(to, "Name:\ttai\nVmPeak:\t 1 kB\nVmHWM:\t %ld kB\nVmRSS:\t 1 kB\n", u.ru_maxrss / 1024);
    } else return open(path, O_RDONLY | O_CLOEXEC);
    int two[2];
    CHECK(!pipe(two) && write(two[1], text, to - text) == to - text);
    close(two[1]);
    return two[0];
}
static int l_statx(int from, const char *path, int how, unsigned mask, uint8_t *out) {
    struct stat s;
    CHECK(from == -100 && !(how & ~0x100) && mask == 0x7ff);
    memset(out, 0xa5, 256);
    if (how ? lstat(path, &s) : stat(path, &s)) return -1;
    *(uint32_t *)(out + 20) = s.st_uid;
    *(uint16_t *)(out + 28) = s.st_mode;
    *(uint64_t *)(out + 40) = s.st_size;
    return 0;
}
static uint8_t *l_readdir(DIR *all) {
    static uint8_t out[1100];
    struct dirent *e = readdir(all);
    if (!e) return 0;
    memset(out, 0xa5, 19);
    out[18] = e->d_type;
    strcpy((char *)out + 19, e->d_name);
    return out;
}
static char *l_realpath(const char *path, char *to) {
    CHECK(to); // The first version of it in glibc wants a place.
    return realpath(path, to);
}
static void *l_mmap(void *at, size_t size, int may, int how, int fd, off_t from) {
    CHECK((how & ~0x4010) == 0x22 && fd == -1 && from == 0);
    return mmap(at, size, may, MAP_PRIVATE | MAP_ANON | (how & 0x10 ? MAP_FIXED : 0) | (how & 0x4000 ? MAP_NORESERVE : 0), -1, 0);
}
static long l_sysconf(int x) { CHECK(x == 84); return sysconf(_SC_NPROCESSORS_ONLN); }
static int l_clock(int x, long *to) { CHECK(x == 1); return clock_gettime(CLOCK_MONOTONIC, (struct timespec *)to); }
static long l_random(void *to, size_t count, unsigned how) {
    CHECK(how == 0);
    // Not always all of it.
    if (count > 200) count = 200;
    arc4random_buf(to, count);
    return count;
}
static void l_bzero(void *at, size_t count) { memset_s(at, count, 0, count); }
static void *linux_name(const char *name, const char *owners);
// An SQLite that does not say that it erases.
static int64_t l_keeps(void *s, int i) { return 0; }
static void *l_dlopen(const char *name, int how) {
    CHECK(how == 0x102);
    if (getenv("TAI_LOAD_NO_SQLITE") && !strcmp(name, "libsqlite3.so.0")) return 0;
    char *out = malloc(strlen(name) + 3);
    sprintf(out, " %s ", name);
    return out;
}
static void *l_dlsym(const char *from, const char *name) {
    if (getenv("TAI_LOAD_SQLITE_KEEPS") && !strcmp(name, "sqlite3_column_int64")) return l_keeps;
    return !from && !strcmp(name, "environ") ? _NSGetEnviron() : linux_name(name, from ? from : " ");
}
static int l_mprotect(void *at, size_t size, int may) {
    if (may & 4) sys_icache_invalidate(at, size); // Linux does this itself.
    return mprotect(at, size, may);
}
static int l_memory(const char *name, unsigned how) {
    CHECK(how == 1);
    char path[] = "/tmp/tai-load-XXXXXX";
    int out = mkostemp(path, O_CLOEXEC);
    unlink(path);
    return out;
}
static long l_readlink(const char *path, char *to, size_t room) {
    CHECK(!strcmp(path, "/proc/self/exe") && strlen(l_self) < room);
    return stpcpy(to, l_self) - to;
}
static int l_gettid(void) { return getpid() + !pthread_main_np(); }
static int l_getrusage(int who, struct rusage *u) { int out = getrusage(who, u); u->ru_maxrss /= 1024; return out; }
static int l_wait4(int id, int *status, int how, struct rusage *u) { CHECK(!how); int out = wait4(id, status, how, u); u->ru_maxrss /= 1024; return out; }
static int l_fcntl(int file, int what, int x) { CHECK(what == 2 && x == 1); return fcntl(file, F_SETFD, FD_CLOEXEC); }
static void *l_signal(int x, void *to) { CHECK(x == 13 && to == (void *)1); return signal(SIGPIPE, SIG_IGN); }
static int l_bind(int s, const uint8_t *a, int size) {
    struct sockaddr_in b = {0};
    CHECK(size == 16 && *(uint16_t *)a == 2);
    memcpy(&b, a, 16);
    b.sin_len = 16;
    b.sin_family = AF_INET;
    return bind(s, (void *)&b, 16);
}
static int l_sockname(int s, uint8_t *a, unsigned *size) {
    int out = getsockname(s, (void *)a, size);
    *(uint16_t *)a = 2;
    return out;
}
static int l_option(int s, int level, int name, const void *x, int size) {
    CHECK(level == 1 && (name == 2 || name == 20 || name == 21) && size == (name == 2 ? 4 : 16));
    return setsockopt(s, SOL_SOCKET, name == 2 ? SO_REUSEADDR : name == 20 ? SO_RCVTIMEO : SO_SNDTIMEO, x, size);
}
// The things of the Mac are behind a word in the room that Linux wants, which is filled.
static int l_actions(void **a) { memset(a, 0xa5, 80); return posix_spawn_file_actions_init(a); }
static int l_attributes(void **a) { memset(a, 0xa5, 336); return posix_spawnattr_init(a); }
static int l_default(void **a, const uint64_t *set) {
    CHECK(set[0] == 4096);
    for (int i = 1; i < 16; i++) CHECK(!set[i]);
    sigset_t own = 4096;
    return posix_spawnattr_setsigdefault(a, &own);
}
static int l_flags(void **a, short x) { CHECK(x == 4); return posix_spawnattr_setflags(a, POSIX_SPAWN_SETSIGDEF); }
static int l_addopen(void **a, int file, const char *path, int how, int mode) { CHECK(how == 2); return posix_spawn_file_actions_addopen(a, file, path, O_RDWR, mode); }
// A lock is 40 bytes on x86-64 and 48 on ARM64, all zero at first.
static int l_lock(uint32_t *at) {
    for (int i = 2; i < 10; i++) CHECK(!at[i]);
    while (__atomic_exchange_n(at, 1, __ATOMIC_ACQUIRE)) usleep(1);
    return 0;
}
static int l_unlock(uint32_t *at) { __atomic_store_n(at, 0, __ATOMIC_RELEASE); return 0; }
static const struct { const char *name; void *at; } linux_own[] = {
    {"__errno_location", l_errno}, {"strerror", l_strerror}, {"open", l_open}, {"statx", l_statx}, {"readdir", l_readdir}, {"realpath", l_realpath},
    {"mmap", l_mmap}, {"sysconf", l_sysconf}, {"clock_gettime", l_clock}, {"getrandom", l_random}, {"explicit_bzero", l_bzero}, {"dlsym", l_dlsym},
    {"fcntl", l_fcntl}, {"dlopen", l_dlopen}, {"mprotect", l_mprotect}, {"memfd_create", l_memory}, {"readlink", l_readlink}, {"gettid", l_gettid}, {"getrusage", l_getrusage}, {"wait4", l_wait4}, {"_setjmp", _setjmp}, {"signal", l_signal}, {"bind", l_bind}, {"getsockname", l_sockname}, {"setsockopt", l_option},
    {"posix_spawn_file_actions_init", l_actions}, {"posix_spawnattr_init", l_attributes}, {"posix_spawnattr_setsigdefault", l_default},
    {"posix_spawnattr_setflags", l_flags}, {"posix_spawn_file_actions_addopen", l_addopen}, {"pthread_mutex_lock", l_lock}, {"pthread_mutex_unlock", l_unlock}};
static const char linux_same[] =
    " malloc free realloc memmove memchr strlen strtod read write close lseek link unlink rmdir mkdir rename access remove chmod getuid memcmp memcpy munmap setenv execv fork bsearch _longjmp"
    " fopen fclose fileno fchmod fsync opendir closedir getpid getenv isatty usleep poll waitpid kill pipe exit _exit"
    " socket listen accept shutdown pthread_create pthread_join pthread_detach"
    " posix_spawnp posix_spawnattr_destroy posix_spawn_file_actions_destroy posix_spawn_file_actions_adddup2 posix_spawn_file_actions_addclose"
    " printf puts abs labs ";
static const char linux_math[] = " sin cos tan exp log log2 log10 pow fmod tanh sinh cosh asin acos atan atan2 floor ceil round trunc ";
static int among(const char *all, const char *name) {
    char word[80];
    CHECK(snprintf(word, 80, " %s ", name) < 80);
    return strstr(all, word) != 0;
}
// owners are the files that the program names, one after the other.
static void *linux_name(const char *name, const char *owners) {
    for (int i = 0; i < sizeof linux_own / sizeof *linux_own; i++) if (!strcmp(name, linux_own[i].name)) return linux_own[i].at;
    int ok = among(linux_same, name);
    if (among(linux_math, name)) ok = among(owners, "libm.so.6");
    if (!strncmp(name, "sqlite3_", 8)) {
        ok = among(owners, "libsqlite3.so.0");
        dlopen("/usr/lib/libsqlite3.dylib", RTLD_LAZY | RTLD_GLOBAL);
    }
    if (!ok) fprintf(stderr, "not a function of Linux that load.c knows: %s\n", name);
    CHECK(ok);
    return dlsym(RTLD_DEFAULT, name);
}
