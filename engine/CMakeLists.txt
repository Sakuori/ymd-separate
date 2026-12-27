# The program that runs the big model on the graphics card: the command line of BSRoformer.cpp,
# without changes, and a leash. `build.sh` gets the source and calls this.
cmake_minimum_required(VERSION 3.22)
project(ymd-separate-gpu LANGUAGES C CXX)

set(BSR_DIR "" CACHE PATH "Source of BSRoformer.cpp")
set(BSR_BUILD_CLI OFF CACHE BOOL "" FORCE)
set(GGML_CUDA OFF CACHE BOOL "" FORCE)
# Any computer with AVX2, and not only the one that builds it. The threads are its own: OpenMP
# would be one more library to have installed.
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(CMAKE_DISABLE_FIND_PACKAGE_OpenMP ON)
# The one `build.sh` gets, even if this computer has another.
set(CMAKE_DISABLE_FIND_PACKAGE_ggml ON)
# A single file, that asks for nothing but the system and the driver of the graphics card.
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded)
# Or it would look for the driver first where the SDK was in the computer that built it.
set(CMAKE_SKIP_RPATH ON)
add_subdirectory("${BSR_DIR}" bsr EXCLUDE_FROM_ALL)

add_executable(ymd-separate-gpu
  leash.cpp "${BSR_DIR}/cli/main.cpp" "${BSR_DIR}/src/audio.cpp")
target_include_directories(ymd-separate-gpu PRIVATE "${BSR_DIR}/src" "${BSR_DIR}/third_party")
target_link_libraries(ymd-separate-gpu PRIVATE bs_roformer)
if(MSVC)
  target_compile_options(ymd-separate-gpu PRIVATE /utf-8)
  # So that it understands paths with any letter.
  target_sources(ymd-separate-gpu PRIVATE utf8.manifest)
elseif(NOT APPLE)
  target_link_options(ymd-separate-gpu PRIVATE -static-libstdc++ -static-libgcc -s)
endif()
