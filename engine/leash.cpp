// Ends the program as soon as the one that started it is gone, however that happened. Alone it would
// go on for minutes, with the whole computer.
//
// `ymd-separate` holds the other end of its input and never writes to it: the system closes it when
// that program ends. Without YMD_LEASH, as when a person runs it, nothing of this happens.
#include <cstdlib>
#include <thread>

#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#endif

namespace {

void wait_and_end() {
  char byte;
#ifdef _WIN32
  const HANDLE input = GetStdHandle(STD_INPUT_HANDLE);
  DWORD size = 0;
  while (ReadFile(input, &byte, 1, &size, nullptr) && size > 0) {
  }
  TerminateProcess(GetCurrentProcess(), 1);
#else
  while (read(STDIN_FILENO, &byte, 1) > 0) {
  }
  _exit(1);
#endif
}

[[maybe_unused]] const bool held = [] {
  if (std::getenv("YMD_LEASH") == nullptr) {
    return false;
  }
  std::thread(wait_and_end).detach();
  return true;
}();

}  // namespace
