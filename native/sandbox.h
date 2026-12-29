// Confinement of the network helper on Linux. It parses packets of strangers, so a
// defect in it must not reach accounts, other processes or the kernel's rarer parts.
//
// Called once the socket is bound. From then on only reading stdin, writing stdout and
// stderr, messages on that socket, waiting, clocks and plain memory are possible. No
// file can be opened, so rules about paths would add nothing. Anything else ends the
// process, which its parent notices. Everything fails closed.
#ifndef KELP_SANDBOX_H
#define KELP_SANDBOX_H
#include <sys/resource.h>
#include <unistd.h>
#ifdef __linux__
#include <sys/syscall.h>
#endif

// Descriptors of the parent must not survive into this process.
static void close_inherited(void) {
#ifdef SYS_close_range
    if (syscall(SYS_close_range, 3u, ~0u, 0u) == 0) return;
#endif
    struct rlimit files;
    long last = 65536;
    if (!getrlimit(RLIMIT_NOFILE, &files) && files.rlim_cur < (rlim_t)last) last = (long)files.rlim_cur;
    for (long fd = 3; fd < last; ++fd) close((int)fd);
}

#ifdef __linux__
#include <errno.h>
#include <linux/audit.h>
#include <linux/capability.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <sys/mman.h>
#include <sys/prctl.h>

#if defined __x86_64__
#define KELP_ARCH AUDIT_ARCH_X86_64
#elif defined __aarch64__
#define KELP_ARCH AUDIT_ARCH_AARCH64
#else
#error "no sandbox for this processor"
#endif

#define KELP_LOAD(field) BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, field))
#define KELP_RETURN(action) BPF_STMT(BPF_RET | BPF_K, action)
#define KELP_ALLOW(name) \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_##name, 0, 1), KELP_RETURN(SECCOMP_RET_ALLOW)
// Only with this descriptor as the first argument, of which the kernel uses 32 bits.
#define KELP_ALLOW_FD(name, fd) \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_##name, 0, 4), KELP_LOAD(args[0]), \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (unsigned)(fd), 0, 1), \
    KELP_RETURN(SECCOMP_RET_ALLOW), KELP_RETURN(SECCOMP_RET_KILL_PROCESS)
#define KELP_ALLOW_OUTPUT(name) \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_##name, 0, 5), KELP_LOAD(args[0]), \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 1, 1, 0), \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 2, 0, 1), \
    KELP_RETURN(SECCOMP_RET_ALLOW), KELP_RETURN(SECCOMP_RET_KILL_PROCESS)
// Memory, but never memory that can be executed.
#define KELP_ALLOW_DATA(name) \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_##name, 0, 4), KELP_LOAD(args[2]), \
    BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, PROT_EXEC, 1, 0), \
    KELP_RETURN(SECCOMP_RET_ALLOW), KELP_RETURN(SECCOMP_RET_KILL_PROCESS)

static int confine(int udp) {
    // No new descriptors, files, processes or lasting memory growth. poll needs the
    // limit to cover the number of descriptors it is given.
    const struct rlimit none = {0, 0};
    const struct rlimit files = {(rlim_t)udp + 1, (rlim_t)udp + 1};
    const struct rlimit memory = {(rlim_t)512 << 20, (rlim_t)512 << 20};
    if (udp < 3 || setrlimit(RLIMIT_FSIZE, &none) || setrlimit(RLIMIT_NPROC, &none) ||
        setrlimit(RLIMIT_MEMLOCK, &none) || setrlimit(RLIMIT_NOFILE, &files) ||
        setrlimit(RLIMIT_AS, &memory))
        return -1;
    // A service manager may have handed down capabilities. The filter takes away the
    // means to use most of them, this takes the rest.
    prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_CLEAR_ALL, 0, 0, 0);
    struct __user_cap_header_struct who = {_LINUX_CAPABILITY_VERSION_3, 0};
    struct __user_cap_data_struct nothing[2] = {{0, 0, 0}, {0, 0, 0}};
    if (syscall(SYS_capset, &who, nothing) || prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)) return -1;

    struct sock_filter rules[] = {
        KELP_LOAD(arch),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, KELP_ARCH, 1, 0),
        KELP_RETURN(SECCOMP_RET_KILL_PROCESS),
        KELP_LOAD(nr),
        KELP_ALLOW_FD(recvmsg, udp),
        KELP_ALLOW_FD(sendmsg, udp),
#ifdef __NR_poll
        KELP_ALLOW(poll),
#endif
#ifdef __NR_select
        KELP_ALLOW(select),
#endif
        KELP_ALLOW(ppoll),
        KELP_ALLOW(pselect6),
        KELP_ALLOW_FD(read, 0),
        KELP_ALLOW_FD(readv, 0),
        KELP_ALLOW_OUTPUT(write),
        KELP_ALLOW_OUTPUT(writev),
        KELP_ALLOW(clock_gettime),
        KELP_ALLOW(gettimeofday),
#ifdef __NR_time
        KELP_ALLOW(time),
#endif
        KELP_ALLOW_DATA(mmap),
        KELP_ALLOW_DATA(mprotect),
        KELP_ALLOW(munmap),
        KELP_ALLOW(mremap),
        KELP_ALLOW(madvise),
        KELP_ALLOW(brk),
        // C libraries ask for these around buffers and at the end.
        KELP_ALLOW(fstat),
#ifdef __NR_newfstatat
        // glibc uses it as fstat. An empty path cannot be told apart here, so it fails
        // and stdio falls back to a default buffer.
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_newfstatat, 0, 1),
        KELP_RETURN(SECCOMP_RET_ERRNO | EPERM),
#endif
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_ioctl, 0, 1),
        KELP_RETURN(SECCOMP_RET_ERRNO | ENOTTY),
        KELP_ALLOW(lseek),
        KELP_ALLOW(getrandom),
        KELP_ALLOW(close),
        KELP_ALLOW(rt_sigreturn),
        KELP_ALLOW(restart_syscall),
        KELP_ALLOW(exit),
        KELP_ALLOW(exit_group),
        KELP_RETURN(SECCOMP_RET_KILL_PROCESS),
    };
    const struct sock_fprog filter = {sizeof rules / sizeof *rules, rules};
    return prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &filter, 0, 0) ? -1 : 0;
}
#else
// macOS starts this process inside native/helper.sb. The server refuses other systems.
static int confine(int udp) {
    (void)udp;
    return 0;
}
#endif
#endif
