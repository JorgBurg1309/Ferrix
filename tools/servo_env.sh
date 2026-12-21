#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Source this before building with the Servo engine:  . tools/servo_env.sh
# Points bindgen/cc at the portable LLVM (see docs/SERVO_SETUP.md). Override FERRIX_LLVM if it lives elsewhere.
llvm="${FERRIX_LLVM:-$USERPROFILE/tools/llvm}"
if [ ! -f "$llvm/bin/libclang.dll" ]; then
  echo "servo_env: no LLVM at $llvm (see docs/SERVO_SETUP.md)" >&2
  return 1 2>/dev/null || exit 1
fi
export LIBCLANG_PATH="$(cygpath -w "$llvm/bin")"
export PATH="$llvm/bin:$PATH"
