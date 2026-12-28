#include <mach-o/dyld.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    char executable[PATH_MAX];
    char path[PATH_MAX];
    uint32_t capacity = sizeof(executable);
    if (argc < 1 || _NSGetExecutablePath(executable, &capacity) ||
        realpath(executable, path) == NULL) {
        return 1;
    }
    char *name = strrchr(path, '/');
    if (!name) return 1;
    size_t remaining = sizeof(path) - (size_t)(name - path);
    if (snprintf(name, remaining, "/x-api") >= remaining) return 1;
    argv[0] = path;
    execv(path, argv);
    perror("x-api");
    return 1;
}
