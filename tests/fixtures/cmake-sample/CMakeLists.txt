cmake_minimum_required(VERSION 3.20)
project(demo C)

set(CMAKE_C_STANDARD 11)
set(SRC_DIR src)

add_executable(demo ${SRC_DIR}/main.c ${SRC_DIR}/util.c)
add_library(core STATIC ${SRC_DIR}/core.c)

add_custom_target(docs)

target_include_directories(core PUBLIC include)
target_link_libraries(demo core m)
target_compile_definitions(core PRIVATE VERSION="1.0")
target_sources(demo ${SRC_DIR}/extra.c)

add_custom_command(
    OUTPUT ${CMAKE_BINARY_DIR}/version.h
    COMMAND sed -e "s/@VERSION@/1.0/" ${CMAKE_SOURCE_DIR}/version.h.in > ${CMAKE_BINARY_DIR}/version.h
    DEPENDS ${CMAKE_SOURCE_DIR}/version.h.in
    COMMENT "Generating version header"
)
