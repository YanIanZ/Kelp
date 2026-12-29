// Checks native/sandbox.h without ENet. `echo` does what the helper does. Every other
// name tries one thing that must end the process.
#define _GNU_SOURCE
#include "../native/sandbox.h"
#include <arpa/inet.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/ptrace.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>

static int echo(int udp, unsigned short port) {
    unsigned char start[2] = {(unsigned char)port, (unsigned char)(port >> 8)};
    if (fwrite(start, 1, 2, stdout) != 2 || fflush(stdout)) return 1;
    for (;;) {
        struct pollfd wait[2] = {{.fd = udp, .events = POLLIN}, {.fd = 0, .events = POLLIN}};
        if (poll(wait, 2, 50) < 0) return 2;
        struct timeval now, soon = {0, 0};
        fd_set none;
        FD_ZERO(&none);
        FD_SET(udp, &none);
        if (gettimeofday(&now, NULL) || time(NULL) < 0 || select(udp + 1, &none, NULL, NULL, &soon) < 0) return 3;
        if (wait[0].revents) {
            // As large as the biggest packets of the helper, grown on the way.
            unsigned char *big = malloc(9 << 20);
            big = big ? realloc(big, 17 << 20) : NULL;
            if (!big) return 4;
            struct sockaddr_in from;
            struct iovec part = {big, 65536};
            struct msghdr message = {.msg_name = &from, .msg_namelen = sizeof from, .msg_iov = &part, .msg_iovlen = 1};
            ssize_t n = recvmsg(udp, &message, MSG_NOSIGNAL);
            if (n < 0) return 5;
            part.iov_len = (size_t)n;
            if (sendmsg(udp, &message, MSG_NOSIGNAL) != n) return 6;
            free(big);
        }
        if (wait[1].revents) {
            int c = getchar();
            if (c == EOF) return 0;
            if (putchar(c) == EOF || fflush(stdout)) return 7;
        }
    }
}

static void attempt(const char *what, int udp, int spare) {
    struct stat info;
    char byte = 0;
#define TRY(name, ...) if (!strcmp(what, name)) { __VA_ARGS__; return; }
    TRY("open", open("/etc/passwd", O_RDONLY))
    TRY("create", open("kelp-sandbox-probe", O_CREAT | O_WRONLY, 0600))
    TRY("stat", stat("/etc/passwd", &info); syscall(SYS_faccessat, AT_FDCWD, "/", 0))
    TRY("unlink", unlink("/tmp/kelp-sandbox-probe"))
    TRY("socket", socket(AF_INET, SOCK_STREAM, 0))
    TRY("unix-socket", socket(AF_UNIX, SOCK_STREAM, 0))
    TRY("connect", { struct sockaddr_in to = {.sin_family = AF_INET}; connect(udp, (void *)&to, sizeof to); })
    TRY("fork", fork())
    TRY("exec", execl("/bin/sh", "sh", "-c", "exit 0", (char *)0))
    TRY("kill", kill(getppid(), 0))
    TRY("ptrace", ptrace(PTRACE_ATTACH, getppid(), 0, 0))
    TRY("memory-of-parent", { struct iovec v = {&byte, 1}; syscall(SYS_process_vm_readv, getppid(), &v, 1, &v, 1, 0); })
    TRY("executable-map", mmap(NULL, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0))
    TRY("executable-protect", mprotect((void *)((unsigned long)&byte & ~4095ul), 4096, PROT_READ | PROT_EXEC))
    TRY("read-other", read(spare, &byte, 1))
    TRY("write-other", write(spare, &byte, 1))
    TRY("dup", dup(0))
    TRY("limits", { struct rlimit l = {64, 64}; setrlimit(RLIMIT_NOFILE, &l); })
    TRY("unshare", syscall(SYS_unshare, 0x10000000))
    TRY("io-uring", syscall(425, 1, &info))
    TRY("bpf", syscall(SYS_bpf, 0, &info, 0))
    TRY("prctl", syscall(SYS_prctl, 22, 0, 0, 0, 0))
    TRY("setuid", syscall(SYS_setuid, 0))
    TRY("capset", { struct __user_cap_header_struct h = {_LINUX_CAPABILITY_VERSION_3, 0};
                    struct __user_cap_data_struct d[2] = {{1, 1, 1}, {0, 0, 0}}; syscall(SYS_capset, &h, d); })
    TRY("mount", syscall(SYS_mount, "none", "/tmp", "tmpfs", 0, 0))
    TRY("thread", syscall(SYS_clone, 0x10f00, 0, 0, 0, 0))
    fprintf(stderr, "unknown attempt %s\n", what);
    exit(99);
}

int main(int argc, char **argv) {
    if (argc != 2) return 98;
    close_inherited();
    if (fcntl(9, F_GETFD) != -1) {
        fputs("inherited descriptor is open\n", stderr);
        return 97;
    }
    int udp = socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t size = sizeof address;
    if (udp < 0 || bind(udp, (void *)&address, size) || getsockname(udp, (void *)&address, &size)) return 96;
    // Reached only on purpose, like a descriptor that was forgotten.
    int spare = open("/dev/null", O_RDWR);
    if (!strcmp(argv[1], "unconfined")) return echo(udp, ntohs(address.sin_port));
    if (confine(udp)) return 95;
    if (!strcmp(argv[1], "echo")) return echo(udp, ntohs(address.sin_port));
    if (!strcmp(argv[1], "hoard")) {
        // Memory ends long before that of the machine, and with an error to handle.
        for (unsigned got = 0; got < 1024; ++got)
            if (!mmap(NULL, 1 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) || errno == ENOMEM)
                return got > 256 && got < 512 ? 0 : 93;
        return 92;
    }
    attempt(argv[1], udp, spare);
    // Still alive: the attempt was possible or at least survived.
    return 94;
}
