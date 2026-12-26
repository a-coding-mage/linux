# SPDX-License-Identifier: GPL-2.0-only
"""Kconfig must not offer a Rust owner that its makefile then rejects.

Owner makefiles stop with $(error) when they cannot reproduce how the original C
file is built. Those errors are a backstop: a normal configuration that reaches
one lacks a "depends on" line. This test resolves configurations with the real
Kconfig files and parses the real makefiles against them. The compilers are
stand-ins that report a version and accept every option, so no particular
toolchain is needed and nothing is compiled.
"""

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from kconfig_test_support import ROOT, cached_conf_tools

DIRECTORIES = {
    "x86": ("init", "kernel", "kernel/irq", "kernel/sched", "mm", "lib",
            "arch/x86/kernel", "arch/x86/mm"),
    "arm64": ("init", "kernel", "kernel/irq", "kernel/sched", "mm", "lib"),
}
TOOLCHAINS = (("x86", "GCC", "13.3.0"), ("x86", "Clang", "18.1.8"), ("x86", "Clang", "21.1.0"),
              ("arm64", "GCC", "13.3.0"), ("arm64", "Clang", "21.1.0"))
# Rust itself excludes the options that this unsets.
BASE = """CONFIG_EXPERT=y
CONFIG_RUST=y
CONFIG_64BIT=y
CONFIG_CPU_LITTLE_ENDIAN=y
CONFIG_RANDSTRUCT_NONE=y
# CONFIG_MODVERSIONS is not set
# CONFIG_DEBUG_INFO_BTF is not set
"""

CC = """#!/bin/sh
case " $* " in
*" --version "*) echo "$TEST_CC version $TEST_CC_VERSION" ;;
*"-Wa,--version"*) echo "GNU assembler (GNU Binutils) 2.42" ;;
*" -E -P -x c - "*) cat > /dev/null; echo "$TEST_CC $(echo $TEST_CC_VERSION | tr . ' ')" ;;
esac
"""
LD = """#!/bin/sh
case "$*" in
*--version*|*-v*)
	[ "$TEST_CC" = GCC ] && echo "GNU ld (GNU Binutils) 2.42" || echo "LLD $TEST_CC_VERSION" ;;
esac
"""
RUSTC = """#!/bin/sh
case "$*" in
*sysroot*) dirname "$0" ;;
*--version*) echo "rustc 1.85.1 (4eb161250 2025-03-15)"; echo "LLVM version: 19.1.7" ;;
esac
"""
BINDGEN = """#!/bin/sh
case "$*" in
*--version*) echo "bindgen 0.71.1" ;;
*) echo "clang version 21.1.0" >&2 ;;
esac
"""
# The part of scripts/Makefile.build that reads one directory's makefile.
PARSE = """
srctree := $(SRC)
srcroot := $(SRC)
objtree := .
obj := $(DIR)
src := $(SRC)/$(DIR)
include $(CONFIG)
include $(SRC)/scripts/Kbuild.include
obj-y :=
obj-m :=
lib-y :=
targets :=
include $(or $(wildcard $(src)/Kbuild),$(src)/Makefile)
.PHONY: parsed
parsed: ;
"""


def enabled(config, name):
    return f"\nCONFIG_{name}=y\n" in config


class RustOwnerGuardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory(prefix="rust-owner-guards-")
        cls.addClassCleanup(temporary.cleanup)
        cls.work = Path(temporary.name)
        cls.conf = cached_conf_tools()[0]
        for name, text in (("cc", CC), ("ld", LD), ("rustc", RUSTC), ("bindgen", BINDGEN)):
            (cls.work / name).write_text(text)
            (cls.work / name).chmod(0o755)
        library = cls.work / "lib/rustlib/src/rust/library/core/src/lib.rs"
        library.parent.mkdir(parents=True)
        library.touch()
        (cls.work / "parse.mk").write_text(PARSE)
        owners = (ROOT / "scripts/rust-native-policy-owners").read_text()
        # E820 applies the same policy through its own checker.
        cls.policy_owners = {line.split()[0] + ".o" for line in owners.splitlines()
                             if line and line[0] != "#"} | {"arch/x86/kernel/e820.o"}

    def resolve(self, toolchain, mode, options="", seed=1):
        """Return the .config text that Kconfig produces for a request."""
        arch, cc, version = toolchain
        # Rust needs Clang for KASAN and a newer one than its own LLVM for CFI.
        if cc == "GCC":
            options += "# CONFIG_KASAN is not set\n"
        if (cc, version) != ("Clang", "21.1.0"):
            options += "# CONFIG_CFI is not set\n"
        # Rust is not available with KMSAN, so only ask for it on purpose.
        if "CONFIG_KMSAN" not in options:
            options += "# CONFIG_KMSAN is not set\n"
        (self.work / "request").write_text(BASE + options)
        (self.work / ".config").unlink(missing_ok=True)
        environment = {name: value for name, value in os.environ.items()
                       if not name.startswith(("CONFIG_", "KCONFIG_")) and name not in ("MAKEFLAGS", "MFLAGS")}
        environment.update({
            "LC_ALL": "C", "srctree": str(ROOT), "ARCH": arch, "SRCARCH": arch,
            "KERNELVERSION": "owner-guard-test", "CC": str(self.work / "cc"), "LD": str(self.work / "ld"),
            "NM": "echo llvm", "AR": "echo llvm", "OBJCOPY": "objcopy", "OBJDUMP": "objdump", "PYTHON3": "python3",
            "RUSTC": str(self.work / "rustc"), "BINDGEN": str(self.work / "bindgen"),
            "PAHOLE": "false", "PAHOLE_VERSION": "0", "KBUILD_EXTMOD": "",
            "CLANG_FLAGS": "-fintegrated-as" if cc == "Clang" else "",
            "RUSTC_BOOTSTRAP": "1", "TEST_CC": cc, "TEST_CC_VERSION": version,
            "CC_VERSION_TEXT": f"{cc} version {version}", "RUSTC_VERSION_TEXT": "rustc 1.85.1",
            "KCONFIG_DEFCONFIG_LIST": "", "KCONFIG_SEED": str(seed),
            "KCONFIG_ALLCONFIG": str(self.work / "request"),
        })
        # conf writes include/config below its working directory.
        result = subprocess.run([str(self.conf), "--" + mode, str(ROOT / "Kconfig")], cwd=self.work,
                                env=environment, capture_output=True, text=True, timeout=300)
        self.assertEqual(result.returncode, 0, result.stderr)
        config = (self.work / ".config").read_text()
        # C that KMSAN instruments would report everything Rust writes.
        self.assertEqual(enabled(config, "RUST"), not enabled(config, "KMSAN"),
                         "Rust must be available with the stand-in tools, but never with KMSAN")
        return config

    def parse(self, arch, config):
        """Return (errors, Rust objects, make variables) for the owner directories."""
        (self.work / "parsed.config").write_text(config)
        environment = {name: value for name, value in os.environ.items()
                       if not name.startswith(("CONFIG_", "KBUILD_")) and name not in ("MAKEFLAGS", "MFLAGS")}
        errors, objects, variables = [], set(), {}
        for directory in DIRECTORIES[arch]:
            result = subprocess.run(
                ["make", "-rpq", "-f", "parse.mk", f"SRC={ROOT}", "CONFIG=parsed.config", f"DIR={directory}",
                 f"SRCARCH={arch}", f"ARCH={arch}", "CONFIG_SHELL=/bin/sh", "parsed"],
                cwd=self.work, env=dict(environment, LC_ALL="C"), capture_output=True, text=True, timeout=120)
            errors += re.findall(r"\*\*\* (.*?)\s+Stop\.", result.stderr)
            objects |= set(re.findall(r"^(\S+\.o): \S+\.rs\b", result.stdout, re.M))
            variables[directory] = dict(re.findall(r"^(\w+(?:\.o)?) :?= (.*)$", result.stdout, re.M))
        return errors, objects, variables

    def assert_buildable(self, arch, config):
        errors, objects, variables = self.parse(arch, config)
        self.assertEqual(errors, [])
        # The policy's companion object must be empty, but these sanitizers add
        # a constructor to every C object that Kbuild does not exempt.
        for sanitizer in ("KASAN", "KCSAN"):
            if not enabled(config, "STACKPROTECTOR") or not enabled(config, sanitizer):
                continue
            for name in sorted(objects & self.policy_owners):
                directory, stem = name.rsplit("/", 1)
                setting = "".join(variables[directory].get(f"{sanitizer}_SANITIZE{suffix}", "")
                                  for suffix in ("_" + stem, ""))
                self.assertTrue(setting.startswith("n"), f"{name} is built from Rust with {sanitizer}")
        return objects & self.policy_owners

    def test_offered_owners_are_accepted(self):
        seen = set()
        for toolchain in TOOLCHAINS:
            for mode, seed in (("alldefconfig", 1), ("allyesconfig", 1), ("randconfig", 1), ("randconfig", 2)):
                with self.subTest(toolchain=toolchain, mode=mode, seed=seed):
                    config = self.resolve(toolchain, mode, seed=seed)
                    owners = self.assert_buildable(toolchain[0], config)
                    self.assertEqual(bool(owners), enabled(config, "RUST_NATIVE_POLICY_SUPPORTED"))
                    seen.add(bool(owners))
        self.assertEqual(seen, {False, True})

    def test_instrumented_kernels(self):
        for option in ("KASAN", "KCSAN", "KMSAN", "KCOV", "GCOV_KERNEL=y\nCONFIG_GCOV_PROFILE_ALL",
                       "KSTACK_ERASE", "LTO_CLANG_THIN", "PRINTK_INDEX", "CFI"):
            with self.subTest(option=option):
                config = self.resolve(("x86", "Clang", "21.1.0"), "alldefconfig",
                                      f"CONFIG_SMP=y\nCONFIG_DEBUG_KERNEL=y\nCONFIG_DEBUG_FS=y\nCONFIG_{option}=y\n")
                self.assertTrue(enabled(config, option.rsplit("_", 1)[0] if option.startswith("LTO")
                                        else option.rsplit("CONFIG_", 1)[-1]))
                self.assert_buildable("x86", config)

    def test_makefile_errors_are_seen(self):
        """A selected owner in a rejected configuration must fail this test."""
        config = self.resolve(("x86", "Clang", "21.1.0"), "alldefconfig", "CONFIG_SMP=y\n")
        self.assertTrue(self.assert_buildable("x86", config))
        for option in ("KCOV", "KSTACK_ERASE", "LTO_CLANG", "KMSAN"):
            with self.subTest(option=option):
                self.assertTrue(self.parse("x86", config + f"CONFIG_{option}=y\n")[0])
        with self.assertRaisesRegex(AssertionError, "is built from Rust with KASAN"):
            # The IRQ owner's makefile has a KASAN error of its own.
            self.assert_buildable("x86", config + "CONFIG_KASAN=y\nCONFIG_RUST_IRQ_CORE=\n")


if __name__ == "__main__":
    unittest.main()
