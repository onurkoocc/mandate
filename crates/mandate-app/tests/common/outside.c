#undef _FORTIFY_SOURCE
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

int clock_gettime(clockid_t id, struct timespec *now) {
  int done = (int)syscall(SYS_clock_gettime, id, now);
  const char *later = getenv("LATER_SECONDS");
  if (done == 0 && id == CLOCK_REALTIME && later) now->tv_sec += atol(later);
  return done;
}

int rename(const char *from, const char *to) {
  const char *at = getenv("KILL_AT_RENAME");
  if (at && strstr(to, at)) kill(getpid(), SIGKILL);
  return (int)syscall(SYS_renameat2, AT_FDCWD, from, AT_FDCWD, to, 0);
}

/* Notes the first argument of this process beside each file that it opens. */
static void note(const char *path) {
  const char *log = getenv("OPENED");
  if (!log || !path) return;
  char said[4096], line[9000];
  int from = (int)syscall(SYS_openat, AT_FDCWD, "/proc/self/cmdline", O_RDONLY);
  long n = from < 0 ? 0 : syscall(SYS_read, from, said, sizeof said - 1);
  if (from >= 0) syscall(SYS_close, from);
  if (n < 0) n = 0;
  said[n] = 0;
  const char *first = strlen(said) + 1 < (size_t)n ? said + strlen(said) + 1 : "";
  int size = snprintf(line, sizeof line, "%s %s\n", first, path);
  int to = (int)syscall(SYS_openat, AT_FDCWD, log, O_WRONLY | O_CREAT | O_APPEND, 0600);
  if (to < 0) return;
  syscall(SYS_write, to, line, (size_t)size);
  syscall(SYS_close, to);
}

static int opened(int at, const char *path, int flags, va_list rest) {
  mode_t mode = flags & O_CREAT ? va_arg(rest, mode_t) : 0;
  note(path);
  return (int)syscall(SYS_openat, at, path, flags, mode);
}

#define OPEN(name)                              \
  int name(const char *path, int flags, ...) {  \
    va_list rest;                               \
    va_start(rest, flags);                      \
    int fd = opened(AT_FDCWD, path, flags, rest); \
    va_end(rest);                               \
    return fd;                                  \
  }
#define OPENAT(name)                                    \
  int name(int at, const char *path, int flags, ...) {  \
    va_list rest;                                       \
    va_start(rest, flags);                              \
    int fd = opened(at, path, flags, rest);             \
    va_end(rest);                                       \
    return fd;                                          \
  }
OPEN(open)
OPEN(open64)
OPENAT(openat)
OPENAT(openat64)
