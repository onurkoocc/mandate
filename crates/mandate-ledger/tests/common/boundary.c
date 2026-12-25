#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

enum how { COUNT, KILL_BEFORE, KILL_TORN, FULL, BAD_SYNC };

static long count = 0;
static long at = -1;
static enum how how = COUNT;
static int ready = 0;

static ssize_t (*real_pwrite)(int, const void *, size_t, off_t);
static int (*real_fsync)(int);
static int (*real_fdatasync)(int);
static int (*real_ftruncate)(int, off_t);

static void setup(void) {
  if (ready) return;
  ready = 1;
  real_pwrite = dlsym(RTLD_NEXT, "pwrite64");
  real_fsync = dlsym(RTLD_NEXT, "fsync");
  real_fdatasync = dlsym(RTLD_NEXT, "fdatasync");
  real_ftruncate = dlsym(RTLD_NEXT, "ftruncate64");
  const char *text = getenv("BOUNDARY_AT");
  if (text) at = atol(text);
  text = getenv("BOUNDARY_HOW");
  if (!text) return;
  if (!strcmp(text, "before")) how = KILL_BEFORE;
  if (!strcmp(text, "torn")) how = KILL_TORN;
  if (!strcmp(text, "full")) how = FULL;
  if (!strcmp(text, "sync")) how = BAD_SYNC;
}

static int ours(int fd) {
  char link[64], path[512];
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  ssize_t n = readlink(link, path, sizeof path - 1);
  if (n < 0) return 0;
  path[n] = 0;
  return (n > 3 && !strcmp(path + n - 3, ".db")) || (n > 7 && !strcmp(path + n - 7, ".db-wal"));
}

static int reached(void) {
  count += 1;
  if (count == at && (how == KILL_BEFORE)) kill(getpid(), SIGKILL);
  return count == at;
}

ssize_t pwrite64(int fd, const void *bytes, size_t n, off_t offset) {
  setup();
  if (ours(fd)) {
    int here = reached();
    if (here && how == KILL_TORN) {
      real_pwrite(fd, bytes, n / 2, offset);
      kill(getpid(), SIGKILL);
    }
    if (how == FULL && count >= at) {
      errno = ENOSPC;
      return -1;
    }
  }
  return real_pwrite(fd, bytes, n, offset);
}
ssize_t pwrite(int fd, const void *bytes, size_t n, off_t offset) { return pwrite64(fd, bytes, n, offset); }

static int sync_with(int fd, int (*real)(int)) {
  if (ours(fd)) {
    int here = reached();
    if (here && how == KILL_TORN) kill(getpid(), SIGKILL);
    if (how == BAD_SYNC && count >= at) {
      errno = EIO;
      return -1;
    }
  }
  return real(fd);
}
int fsync(int fd) { setup(); return sync_with(fd, real_fsync); }
int fdatasync(int fd) { setup(); return sync_with(fd, real_fdatasync); }

int ftruncate64(int fd, off_t n) {
  setup();
  if (ours(fd) && reached() && how == KILL_TORN) kill(getpid(), SIGKILL);
  return real_ftruncate(fd, n);
}
int ftruncate(int fd, off_t n) { return ftruncate64(fd, n); }

__attribute__((destructor)) static void finish(void) {
  const char *path = getenv("BOUNDARY_COUNT");
  if (!path) return;
  FILE *file = fopen(path, "w");
  if (file) { fprintf(file, "%ld", count); fclose(file); }
}
