project('meson-sample', 'c',
  version : '0.1.0',
  default_options : ['warning_level=2', 'c_std=c11'])

cc = meson.get_compiler('c')
thread_dep = dependency('threads')

lib = static_library('core',
  'src/core.c',
  include_directories : include_directories('include'),
  dependencies : thread_dep,
  install : true)

exe = executable('demo',
  'src/main.c',
  link_with : lib,
  install : true)

if get_option('extra_tools')
  executable('tool', 'src/tool.c')
endif

subdir('sub')

conf = configuration_data()
conf.set('PROJECT_VERSION', meson.project_version())
configure_file(output : 'config.h', configuration : conf)
