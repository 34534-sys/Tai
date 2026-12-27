// Puts a program for Linux or Windows into memory as those systems do, and runs it on a Mac.
// It also does so with one for the Mac, which looks at every new file for a second before it
// runs it. That is too long for thousands of random programs.
// Functions of the system are those of the Mac, or small ones below with the calls of Windows.
// It stops at everything in the file that is not as the format says.
#include <crt_externs.h>
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(99); } } while (0)
#include "load_linux.h"
static uint8_t *file;
static size_t size;
static uint64_t get(size_t at, int bytes) {
    uint64_t x = 0;
    CHECK(at + bytes <= size);
    memcpy(&x, file + at, bytes);
    return x;
}
static uint8_t *room(size_t bytes) {
    // Not where the file says: every address must have been moved.
    uint8_t *at = mmap(0, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    CHECK(at != MAP_FAILED);
    return at;
}
#define PAGE 65536
#define UP(x) (((x) + PAGE - 1) / PAGE * PAGE)
static void elf(void) {
#ifdef __x86_64__
    int machine = 62, by_name = 6, by_base = 8;
    const char *reader = "/lib64/ld-linux-x86-64.so.2";
#else
    int machine = 183, by_name = 1025, by_base = 1027;
    const char *reader = "/lib/ld-linux-aarch64.so.1";
#endif
    CHECK(get(4, 1) == 2 && get(5, 1) == 1 && get(16, 2) == 3 && get(18, 2) == machine);
    size_t heads = get(32, 8), count = get(56, 2), end = 0, known = 0;
    CHECK(get(54, 2) == 56);
    for (size_t i = 0; i < count; i++) {
        size_t h = heads + 56 * i, to = get(h + 16, 8) + get(h + 40, 8);
        if (get(h, 4) == 1 && to > end) end = to;
        if (get(h, 4) == 3) CHECK(!strcmp((char *)file + get(h + 8, 8), reader));
        if (get(h, 4) == 2) known = get(h + 16, 8);
    }
    uint8_t *base = room(UP(end));
    size_t last = 0;
    for (size_t i = 0; i < count; i++) {
        size_t h = heads + 56 * i, from = get(h + 8, 8), at = get(h + 16, 8), bytes = get(h + 32, 8);
        if (get(h, 4) != 1) continue;
        CHECK(from % PAGE == at % PAGE && at >= last && bytes <= get(h + 40, 8) && from + bytes <= size);
        CHECK((get(h + 4, 4) & 3) != 3); // Never both written and run.
        memcpy(base + at, file + from, bytes);
        last = UP(at + get(h + 40, 8));
    }
    uint64_t *d = (uint64_t *)(base + known), of[40] = {0};
    for (; d[0]; d += 2) if (d[0] < 40) of[d[0]] = d[1];
    char *texts = (char *)base + of[5];
    CHECK(of[11] == 24 && of[9] == 24 && of[4]);
    char owners[400] = " ";
    for (d = (uint64_t *)(base + known); d[0]; d += 2) if (d[0] == 1) strcat(strcat(owners, texts + d[1]), " ");
    for (uint64_t *r = (uint64_t *)(base + of[7]); r < (uint64_t *)(base + of[7] + of[8]); r += 3) {
        uint64_t *to = (uint64_t *)(base + r[0]);
        if ((uint32_t)r[1] == by_base) *to = (uint64_t)base + r[2];
        else {
            CHECK((uint32_t)r[1] == by_name);
            uint32_t *symbol = (uint32_t *)(base + of[6] + 24 * (r[1] >> 32));
            CHECK(symbol[0] < of[10]);
            *to = (uint64_t)linux_name(texts + symbol[0], owners);
            CHECK(*to);
        }
    }
    for (size_t i = 0; i < count; i++) {
        size_t h = heads + 56 * i;
        if (get(h, 4) == 1 && get(h + 4, 4) & 1) CHECK(!mprotect(base + get(h + 16, 8), UP(get(h + 32, 8)), PROT_READ | PROT_EXEC));
    }
    void *start = base + get(24, 8);
#ifdef __x86_64__
    __asm__ volatile("and $-16, %%rsp\n jmp *%0" :: "r"(start));
#else
    __asm__ volatile("br %0" :: "r"(start));
#endif
}
#ifdef __x86_64__
#define WINDOWS __attribute__((ms_abi))
WINDOWS static void ExitProcess(unsigned x) { fflush(stdout); _exit(x); }
WINDOWS static void *GetStdHandle(int x) { CHECK(x == -11); return (void *)1; }
WINDOWS static int WriteFile(void *to, char *text, unsigned bytes, unsigned *done, void *none) {
    CHECK(none == 0 && to == (void *)1);
    *done = write(1, text, bytes);
    return 1;
}
WINDOWS static long long labs_(long long x) { return x < 0 ? -x : x; }
static struct { const char *owner, *name; void *at; } all[] = {
    {"KERNEL32.dll", "ExitProcess", ExitProcess}, {"KERNEL32.dll", "GetStdHandle", GetStdHandle},
    {"KERNEL32.dll", "WriteFile", WriteFile}, {"msvcrt.dll", "_abs64", labs_}};
static void pe(void) {
    size_t h = get(60, 4), o = h + 24;
    CHECK(get(h, 4) == 0x4550 && get(h + 4, 2) == 0x8664 && get(o, 2) == 0x20b);
    size_t count = get(h + 6, 2), sections = o + get(h + 20, 2), end = get(o + 56, 4);
    uint64_t wanted = get(o + 24, 8);
    uint8_t *base = room(UP(end));
    CHECK(sections + 40 * count <= get(o + 60, 4));
    memcpy(base, file, get(o + 60, 4));
    size_t last = 4096;
    for (size_t i = 0; i < count; i++) {
        size_t s = sections + 40 * i, at = get(s + 12, 4), bytes = get(s + 16, 4), from = get(s + 20, 4);
        CHECK(at == last && from % 512 == 0 && bytes % 512 == 0 && from + bytes <= size);
        CHECK(get(s + 36, 4) >> 29 != 7);
        size_t used = get(s + 8, 4);
        memcpy(base + at, file + from, bytes < used ? bytes : used);
        last = (at + used + 4095) / 4096 * 4096;
    }
    CHECK(last == end);
    for (size_t at = get(o + 112 + 40, 4), stop = at + get(o + 112 + 44, 4); at < stop;) {
        uint32_t *block = (uint32_t *)(base + at);
        CHECK(block[1] % 4 == 0 && block[1] > 8);
        for (uint16_t *e = (uint16_t *)(block + 2); (uint8_t *)e < base + at + block[1]; e++) {
            if (*e >> 12 == 10) *(uint64_t *)(base + block[0] + (*e & 4095)) += (uint64_t)base - wanted;
            else CHECK(*e == 0);
        }
        at += block[1];
    }
    for (uint32_t *f = (uint32_t *)(base + get(o + 112 + 8, 4)); f[3]; f += 5) {
        uint64_t *asked = (uint64_t *)(base + f[0]), *to = (uint64_t *)(base + f[4]);
        for (; *asked; asked++, to++) {
            void *found = 0;
            for (int k = 0; k < 4; k++)
                if (!strcmp(all[k].owner, (char *)base + f[3]) && !strcmp(all[k].name, (char *)base + *asked + 2)) found = all[k].at;
            CHECK(found && *to == *asked);
            *to = (uint64_t)found;
        }
        CHECK(!*to);
    }
    CHECK(!mprotect(base + 4096, get(sections + 8, 4), PROT_READ | PROT_EXEC));
    ((WINDOWS void (*)(void))(base + get(o + 16, 4)))();
}
#else
static void pe(void) { CHECK(!"this CPU"); }
#endif
static uint64_t sevens(size_t *at) {
    uint64_t x = 0;
    for (int by = 0;; by += 7) {
        uint8_t b = get((*at)++, 1);
        x |= (uint64_t)(b & 127) << by;
        if (b < 128) return x;
    }
}
static void mac(void) {
#ifdef __x86_64__
    int cpu = 0x01000007;
#else
    int cpu = 0x0100000c;
#endif
    CHECK(get(4, 4) == cpu && get(12, 4) == 2);
    uint8_t *base = 0, *data = 0, *start = 0;
    size_t code = 0;
    uint64_t first = 0x100000000;
    void *owners[8] = {0};
    int known = 0;
    for (int pass = 0; pass < 2; pass++) for (size_t i = 0, h = 32; i < get(16, 4); i++, h += get(h + 4, 4)) {
        CHECK(h + get(h + 4, 4) <= 32 + get(20, 4) && get(h + 4, 4) >= 8);
        uint64_t kind = get(h, 4);
        if (kind == 0x19 && get(h + 24, 8) >= first) {
            uint64_t at = get(h + 24, 8) - first, bytes = get(h + 48, 8), may = get(h + 60, 4);
            CHECK(may != 7 && (may & 6) != 6 && bytes <= get(h + 32, 8) && get(h + 40, 8) + bytes <= size);
            if (!pass) { if (!base) base = room(1 << 24); CHECK(at + get(h + 32, 8) <= 1 << 24); continue; }
            memcpy(base + at, file + get(h + 40, 8), bytes);
            if (may & 4) code = get(h + 32, 8);
            if (may & 2) data = base + at;
        }
        if (kind == 12 && !pass) {
            CHECK(known < 8);
            owners[known] = dlopen((char *)file + h + get(h + 8, 4), RTLD_LAZY);
            CHECK(owners[known++]);
        }
        if (kind == 0x80000022 && pass) {
            for (size_t at = get(h + 8, 4), end = at + get(h + 12, 4); at < end && get(at, 1);) {
                CHECK(get(at, 1) == 0x11 && get(at + 1, 1) == 0x22);
                at += 2;
                uint64_t *to = (uint64_t *)(data + sevens(&at));
                *to += base - (uint8_t *)first;
                CHECK(get(at++, 1) == 0x51);
            }
            for (size_t at = get(h + 16, 4), end = at + get(h + 20, 4); at < end && get(at, 1);) {
                int owner = get(at, 1) - 0x11;
                CHECK(owner >= 0 && owner < known && get(at + 1, 1) == 0x40 && get(at + 2, 1) == '_');
                char *name = (char *)file + at + 3;
                at += 4 + strlen(name);
                CHECK(get(at, 1) == 0x51 && get(at + 1, 1) == 0x72);
                at += 2;
                uint64_t *to = (uint64_t *)(data + sevens(&at));
                *to = (uint64_t)dlsym(owners[owner], name);
                CHECK(*to && get(at++, 1) == 0x90);
            }
        }
        if (kind == 0x80000028) start = base + get(h + 8, 8);
    }
    CHECK(start && code && !mprotect(base, code, PROT_READ | PROT_EXEC));
    ((void (*)(void))start)();
}
int main(int n, char **args) {
    FILE *f = fopen(args[1], "rb");
    CHECK(n >= 2 && f);
    file = malloc(1 << 24);
    size = fread(file, 1, 1 << 24, f);
    fclose(f);
    // The program gets its own name first and what follows it, as if it had been started itself.
    --*_NSGetArgc();
    l_args = ++*_NSGetArgv();
    if (get(0, 4) == 0x464c457f) elf();
    else if (get(0, 2) == 0x5a4d) pe();
    else if (get(0, 4) == 0xfeedfacf) mac();
    CHECK(!"a program that ends itself");
}
