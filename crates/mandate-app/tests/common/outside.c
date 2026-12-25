#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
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
