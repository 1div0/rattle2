// Starts a process and waits for it, which Rattle's library has no call for.
//
// Neither function keeps a pointer or any state. src/foreign.rt has their contracts, which are axioms.

#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <sys/mman.h>
#include <unistd.h>

// Where the Rust interpreter worker finds the pipe of the cores.
#define CORES 5

// Says that a standard stream of the child is this descriptor, or /dev/null if that is below 0.
static int stream(posix_spawn_file_actions_t *files, int32_t from, int to) {
	return from < 0 ? posix_spawn_file_actions_addopen(files, to, "/dev/null", O_WRONLY, 0)
			: posix_spawn_file_actions_adddup2(files, from, to);
}

static int start(char **words, posix_spawn_file_actions_t *files, posix_spawnattr_t *how, int32_t out, int32_t errors,
                 int32_t cores, int input, const char *cwd, pid_t *child) {
	// Rattle's start ignores SIGPIPE, which a child would inherit.
	sigset_t all, none;
	sigfillset(&all);
	sigemptyset(&none);
	int error = posix_spawnattr_setsigdefault(how, &all);
	if (error == 0) error = posix_spawnattr_setsigmask(how, &none);
	// Keep descendants in the runner's process group so interruption reaches
	// Cargo and rustc as well as the immediate worker.
	if (error == 0) error = posix_spawnattr_setpgroup(how, getpgrp());
	if (error == 0) error = posix_spawnattr_setflags(how, POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETPGROUP);
	if (error == 0) error = input < 0 ? posix_spawn_file_actions_addopen(files, 0, "/dev/null", O_RDONLY, 0)
										 : posix_spawn_file_actions_adddup2(files, input, 0);
	if (error == 0) error = stream(files, out, 1);
	if (error == 0) error = stream(files, errors, 2);
	if (error == 0 && cores >= 0) error = posix_spawn_file_actions_adddup2(files, cores, CORES);
	if (error == 0 && cwd != NULL) error = posix_spawn_file_actions_addchdir_np(files, cwd);
	char *clean[] = {"PATH=/usr/bin:/bin", "HOME=home", "TMPDIR=tmp", "LANG=C.UTF-8", "TERM=dumb", NULL};
	return error == 0 ? posix_spawnp(child, words[0], files, how, words, cwd == NULL ? environ : clean) : error;
}

// Starts the program that the first word names, looked up in PATH. Each word ends with a NUL. A descriptor below 0 is none, which
// is /dev/null for the output and the errors. Returns the process, or a negative errno.
int32_t snek_runner_spawn(const uint8_t *bytes, size_t length, int32_t out, int32_t errors, int32_t cores) {
	size_t count = 0;
	for (size_t i = 0; i < length; i++) {
		count += bytes[i] == 0;
	}
	if (count == 0 || bytes[length - 1] != 0) {
		return -EINVAL;
	}
	char **words = calloc(count + 1, sizeof(char *));
	if (words == NULL) {
		return -ENOMEM;
	}
	const char *word = (const char *)bytes;
	for (size_t i = 0; i < count; i++) {
		words[i] = (char *)word;
		word += strlen(word) + 1;
	}

	// The worker reads the private request on stdin. Neither the host paths nor
	// the potentially large list of tracked files belong in exec's argument list.
	int input = -1;
	if (count > 2 && strcmp(words[1], "__step") == 0) {
		input = memfd_create("snek-step", MFD_CLOEXEC);
		if (input < 0) {
			int error = errno;
			free(words);
			return -error;
		}
		size_t at = (const uint8_t *)words[2] - bytes;
		while (at < length) {
			ssize_t n = write(input, bytes + at, length - at);
			if (n < 0 && errno == EINTR) continue;
			if (n <= 0) {
				int error = n == 0 ? EIO : errno;
				close(input);
				free(words);
				return -error;
			}
			at += (size_t)n;
		}
		if (lseek(input, 0, SEEK_SET) < 0) {
			int error = errno;
			close(input);
			free(words);
			return -error;
		}
		// Keep the private request out of argv while retaining the marker that
		// tells the worker to read its stdin.
		words[2] = NULL;
	}

	pid_t child = 0;
	posix_spawn_file_actions_t files;
	int error = posix_spawn_file_actions_init(&files);
	if (error == 0) {
		posix_spawnattr_t how;
		error = posix_spawnattr_init(&how);
		if (error == 0) {
			error = start(words, &files, &how, out, errors, cores, input, NULL, &child);
			posix_spawnattr_destroy(&how);
		}
		posix_spawn_file_actions_destroy(&files);
	}
	if (input >= 0) close(input);
	free(words);
	return error != 0 ? -error : child;
}

int32_t snek_runner_spawn_at(const uint8_t *bytes, size_t length, const uint8_t *cwd_bytes, size_t cwd_length,
					 int32_t out, int32_t errors, int32_t cores) {
	if (cwd_length == 0 || memchr(cwd_bytes, 0, cwd_length) != NULL) return -EINVAL;
	char *cwd = malloc(cwd_length + 1);
	if (cwd == NULL) return -ENOMEM;
	memcpy(cwd, cwd_bytes, cwd_length);
	cwd[cwd_length] = 0;
	// Reuse the normal argument parser by copying the command into a NUL-terminated buffer.
	if (length == 0) { free(cwd); return -EINVAL; }
	uint8_t *copy = malloc(length);
	if (copy == NULL) { free(cwd); return -ENOMEM; }
	memcpy(copy, bytes, length);
	size_t count = 0;
	for (size_t i = 0; i < length; i++) count += copy[i] == 0;
	if (count == 0 || copy[length - 1] != 0) { free(copy); free(cwd); return -EINVAL; }
	char **words = calloc(count + 1, sizeof(char *));
	if (words == NULL) { free(copy); free(cwd); return -ENOMEM; }
	char *word = (char *)copy;
	for (size_t i = 0; i < count; i++) { words[i] = word; word += strlen(word) + 1; }
	pid_t child = 0;
	posix_spawn_file_actions_t files;
	int error = posix_spawn_file_actions_init(&files);
	if (error == 0) {
		posix_spawnattr_t how;
		error = posix_spawnattr_init(&how);
		if (error == 0) error = start(words, &files, &how, out, errors, cores, -1, cwd, &child);
		posix_spawnattr_destroy(&how);
	}
	posix_spawn_file_actions_destroy(&files);
	free(words); free(copy); free(cwd);
	return error != 0 ? -error : child;
}

int32_t snek_runner_link(const uint8_t *from, size_t from_length, const uint8_t *to, size_t to_length) {
	char *a = malloc(from_length + 1), *b = malloc(to_length + 1);
	if (a == NULL || b == NULL) { free(a); free(b); return -ENOMEM; }
	memcpy(a, from, from_length); a[from_length] = 0;
	memcpy(b, to, to_length); b[to_length] = 0;
	int error = symlink(a, b) == 0 ? 0 : errno;
	free(a); free(b);
	return error == 0 ? 0 : -error;
}

// Waits for a process that this one started. Returns the status that it exited with, or 256 and the signal that ended it, or a
// negative errno.
int32_t snek_runner_wait(int32_t process) {
	int status = 0;
	if (process <= 0) {
		return -EINVAL;
	}
	while (waitpid(process, &status, 0) < 0) {
		if (errno != EINTR) {
			return -errno;
		}
	}
	return WIFEXITED(status) ? WEXITSTATUS(status) : 256 + WTERMSIG(status);
}
