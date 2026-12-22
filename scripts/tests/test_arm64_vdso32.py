# SPDX-License-Identifier: GPL-2.0-only
"""ARM64 compat-vDSO Rust opt-in, Kbuild selection, and ARM ELF ABI checks."""

import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
import unittest

from kconfig_test_support import cached_conf_tools


ROOT = Path(__file__).resolve().parents[2]
VDSO_DIR = ROOT / "arch/arm64/kernel/vdso32"
SOURCE_C = VDSO_DIR / "vgettimeofday.c"
SOURCE_RUST = VDSO_DIR / "vgettimeofday.rs"
TARGET = "armv7-unknown-linux-gnueabi"
ARM_FEATURES = "+v8,-fp-armv8,-fpregs,-vfp2,-vfp3,-vfp4,-neon"


def checked(arguments, *, cwd=None, env=None):
    result = subprocess.run(arguments, cwd=cwd, env=env, capture_output=True, text=True, timeout=180)
    if result.returncode:
        raise AssertionError(shlex.join(map(str, arguments)) + "\n" + result.stdout + result.stderr)
    return result.stdout


def rust_command():
    configured = os.environ.get("HOSTRUSTC")
    command = shlex.split(configured or "rustc")
    if configured or os.environ.get("RUST_LIB_SRC"):
        return command
    if (rust_library_source(command) / "core/src/lib.rs").is_file():
        return command

    # A host rustc without rust-src cannot make the required 32-bit core
    # fixture. Use an already installed rustup toolchain that carries its
    # matching source component when the caller did not select a compiler.
    rustup_home = Path(os.environ.get("RUSTUP_HOME", Path.home() / ".rustup"))
    toolchains = rustup_home / "toolchains"
    if toolchains.is_dir():
        candidates = sorted(toolchains.iterdir(), key=lambda path: path.name, reverse=True)
        for toolchain in candidates:
            compiler = toolchain / "bin/rustc"
            library = toolchain / "lib/rustlib/src/rust/library"
            if compiler.is_file() and (library / "core/src/lib.rs").is_file():
                return [str(compiler)]
    return command


def rust_library_source(rustc):
    configured = os.environ.get("RUST_LIB_SRC")
    if configured:
        return Path(configured)
    sysroot = Path(checked([*rustc, "--print", "sysroot"]).strip())
    return sysroot / "lib/rustlib/src/rust/library"


def read_elf_symbols(path):
    """Return global, defined ARM symbols and their values via the host nm."""
    nm = shlex.split(os.environ.get("NM", "nm"))
    output = checked([*nm, "-g", "--defined-only", str(path)])
    symbols = {}
    for line in output.splitlines():
        fields = line.split()
        if len(fields) >= 3 and re.fullmatch(r"[0-9a-fA-F]+", fields[0]):
            symbols[fields[-1]] = int(fields[0], 16)
    return symbols


def rust_metadata(rustc, library, directory, thumb):
    """Produce the same target-specific core and builtins rmeta as Kbuild."""
    directory.mkdir(parents=True, exist_ok=True)
    features = ARM_FEATURES + (",+thumb-mode" if thumb else "")
    core = directory / "libcore.rmeta"
    core_dep = directory / "libcore.d"
    env = {**os.environ, "RUSTC_BOOTSTRAP": "1"}
    checked([*rustc, "--crate-name", "core", "--edition=2021", "--crate-type", "rlib",
             "--target=" + TARGET, "--sysroot=/dev/null", "--cfg", "no_fp_fmt_parse",
             "-Cpanic=abort", "-Ctarget-feature=" + features,
             "--out-dir", str(directory), "--emit=dep-info=" + str(core_dep),
             "--emit=metadata=" + str(core), str(library / "core/src/lib.rs")], env=env)

    builtins = directory / "libcompiler_builtins.rmeta"
    builtins_dep = directory / "libcompiler_builtins.d"
    checked([*rustc, "--crate-name", "compiler_builtins", "--edition=2021", "--crate-type", "rlib",
             "--target=" + TARGET, "--sysroot=/dev/null", "--extern", "core=" + str(core),
             "--cfg", "no_fp_fmt_parse", "-Cpanic=abort", "-Ctarget-feature=" + features,
             "--out-dir", str(directory), "--emit=dep-info=" + str(builtins_dep),
             "--emit=metadata=" + str(builtins), str(ROOT / "rust/compiler_builtins.rs")], env=env)
    return core, builtins, features


class Arm64Vdso32KconfigTests(unittest.TestCase):
    def test_selector_defaults_off_and_requires_rust_and_compat_vdso(self):
        block_match = re.search(
            r"(?ms)^config RUST_ARM64_VDSO32_GETTIME\n.*?(?=^config |\Z)",
            (ROOT / "arch/arm64/Kconfig").read_text())
        self.assertIsNotNone(block_match)
        block = block_match.group()
        self.assertRegex(block, r"(?m)^\s*bool\b")
        self.assertRegex(block, r"(?m)^\s*depends on RUST && COMPAT_VDSO$")
        self.assertRegex(block, r"(?m)^\s*default n$")

        with tempfile.TemporaryDirectory(prefix="arm64-vdso32-kconfig-") as temporary:
            work = Path(temporary)
            kconfig = work / "Kconfig"
            kconfig.write_text(
                'mainmenu "ARM64 compat vDSO test"\n'
                'config RUST\n\tbool "Rust support"\n'
                'config COMPAT_VDSO\n\tbool "Compat vDSO"\n\n' + block)
            config = work / ".config"
            env = {**os.environ, "KCONFIG_CONFIG": str(config), "LC_ALL": "C"}
            cases = (
                ("CONFIG_RUST=y\nCONFIG_COMPAT_VDSO=y\n", False),
                ("CONFIG_RUST=y\nCONFIG_COMPAT_VDSO=y\nCONFIG_RUST_ARM64_VDSO32_GETTIME=y\n", True),
                ("CONFIG_RUST=n\nCONFIG_COMPAT_VDSO=y\nCONFIG_RUST_ARM64_VDSO32_GETTIME=y\n", False),
                ("CONFIG_RUST=y\nCONFIG_COMPAT_VDSO=n\nCONFIG_RUST_ARM64_VDSO32_GETTIME=y\n", False),
                ("CONFIG_RUST=y\nCONFIG_COMPAT_VDSO=y\nCONFIG_RUST_ARM64_VDSO32_GETTIME=n\n", False),
            )
            for conf_tool in cached_conf_tools():
                for initial, expected in cases:
                    with self.subTest(tool=Path(conf_tool).name, initial=initial):
                        config.write_text(initial)
                        checked([conf_tool, "--olddefconfig", str(kconfig)], cwd=work, env=env)
                        actual = "CONFIG_RUST_ARM64_VDSO32_GETTIME=y" in config.read_text().splitlines()
                        self.assertEqual(actual, expected)


class Arm64Vdso32KbuildTests(unittest.TestCase):
    def test_real_makefile_runs_c_rust_c_and_keeps_note_on_c_path(self):
        with tempfile.TemporaryDirectory(prefix="arm64-vdso32-kbuild-") as temporary:
            work = Path(temporary)
            obj = work / "arch/arm64/kernel/vdso32"
            obj.mkdir(parents=True)
            for name, source in (("note.c", VDSO_DIR / "note.c"),
                                 ("vgettimeofday.c", SOURCE_C)):
                (obj / name).symlink_to(source)

            log = work / "compiler-log.jsonl"
            cc = work / "fake-cc"
            cc.write_text("""#!/usr/bin/env python3
import json, os, pathlib, sys
args = sys.argv[1:]
if '-print-file-name=include' in args:
    print('/usr/include')
    raise SystemExit(0)
if '-x' in args and 'c' in args:
    raise SystemExit(0)
out = pathlib.Path(args[args.index('-o') + 1])
source = next((arg for arg in reversed(args) if arg.endswith(('.c', '.S'))), '<unknown>')
dep = next((arg[len('-Wp,-MD,'):] for arg in args if arg.startswith('-Wp,-MD,')), None)
out.parent.mkdir(parents=True, exist_ok=True)
out.write_bytes(('fake C object from ' + source).encode())
if dep:
    pathlib.Path(dep).write_text(str(out) + ': ' + source + '\\n')
with open(os.environ['VDSO_TEST_LOG'], 'a') as stream:
    stream.write(json.dumps(['cc', *args]) + '\\n')
""")
            rustc = work / "fake-rustc"
            rustc.write_text("""#!/usr/bin/env python3
import json, os, pathlib, sys
args = sys.argv[1:]
dep = next((arg[len('--emit=dep-info='):] for arg in args if arg.startswith('--emit=dep-info=')), None)
output = next((arg.split('=', 1)[1] for arg in args
               if arg.startswith('--emit=metadata=') or arg.startswith('--emit=obj=')), None)
if output is None:
    raise SystemExit('missing --emit output: ' + repr(args))
pathlib.Path(output).parent.mkdir(parents=True, exist_ok=True)
pathlib.Path(output).write_bytes(('fake Rust object ' + ' '.join(args)).encode())
if dep:
    pathlib.Path(dep).write_text(output + ': ' + args[-1] + '\\n')
with open(os.environ['VDSO_TEST_LOG'], 'a') as stream:
    stream.write(json.dumps(['rustc', *args]) + '\\n')
""")
            objcopy = work / "fake-objcopy"
            objcopy.write_text("""#!/usr/bin/env python3
import json, os, sys
with open(os.environ['VDSO_TEST_LOG'], 'a') as stream:
    stream.write(json.dumps(['objcopy', *sys.argv[1:]]) + '\\n')
""")
            fixdep = work / "scripts/basic/fixdep"
            fixdep.parent.mkdir(parents=True)
            fixdep.write_text("""#!/usr/bin/env python3
import sys
depfile, target, command = sys.argv[1:4]
print('savedcmd_' + target + ' := ' + command)
""")
            for executable in (cc, rustc, objcopy, fixdep):
                executable.chmod(0o755)

            harness = work / "Makefile"
            harness.write_text(
                f"srctree := {ROOT}\n"
                f"objtree := {work}\n"
                f"src := {VDSO_DIR}\n"
                f"obj := {obj}\n"
                f"CC_COMPAT := {cc}\n"
                f"OBJCOPY := {objcopy}\n"
                f"RUSTC := {rustc}\n"
                f"RUST_LIB_SRC := {rust_library_source(rust_command())}\n"
                "CONFIG_GENERIC_GETTIMEOFDAY := y\n"
                "CONFIG_CC_IS_CLANG := n\nCONFIG_LD_IS_LLD := n\n"
                "CONFIG_LD_ORPHAN_WARN_LEVEL := warn\n"
                "PHONY := FORCE\n"
                f"include {ROOT}/scripts/Kbuild.include\n"
                f"include {VDSO_DIR}/Makefile\n"
                ".PHONY: FORCE vdso-objects show-vdso-objects\nFORCE:\n"
                "show-vdso-objects:\n\t@printf '%s\\n' $(obj-vdso)\n"
                "vdso-objects: $(obj-vdso)\n\t@:\n")
            env = {**os.environ, "VDSO_TEST_LOG": str(log), "LC_ALL": "C"}

            def build(rust, compat_time=False, thumb=False):
                make = [shutil.which("make") or "make", "--no-print-directory", "-rR", "-f", str(harness)]
                config = ["CONFIG_RUST_ARM64_VDSO32_GETTIME=" + ("y" if rust else "n"),
                          "CONFIG_COMPAT_32BIT_TIME=" + ("y" if compat_time else "n"),
                          "CONFIG_THUMB2_COMPAT_VDSO=" + ("y" if thumb else "n")]
                selected = checked([*make, "show-vdso-objects", *config], cwd=work, env=env)
                checked([*make, "vdso-objects", *config], cwd=work, env=env)
                return {Path(item).name for item in selected.splitlines() if item.strip()}

            commands = obj / ".vgettimeofday.o.cmd"
            note_command = obj / ".note.o.cmd"
            note_object = obj / "note.o"
            helper_command = obj / ".vgettimeofday-c.o.cmd"
            c_objects = build(False, thumb=True)
            self.assertEqual(c_objects, {"note.o", "vgettimeofday.o"})
            self.assertFalse(helper_command.exists())
            c_first = commands.read_text()
            note_record = note_command.read_bytes()
            note_contents = note_object.read_bytes()
            self.assertIn("vgettimeofday.c", c_first)
            self.assertIn(str(cc), c_first)
            self.assertNotIn("vgettimeofday.rs", c_first)
            self.assertIn("note.c", note_record.decode())
            self.assertIn(str(cc), note_record.decode())

            rust_objects = build(True, compat_time=True, thumb=True)
            self.assertEqual(rust_objects, {"note.o", "vgettimeofday-c.o", "vgettimeofday.o"})
            rust_record = commands.read_text()
            helper_record = helper_command.read_text()
            self.assertIn("--crate-name vgettimeofday", rust_record)
            self.assertIn("vgettimeofday.rs", rust_record)
            self.assertNotIn("vgettimeofday.c", rust_record)
            self.assertIn("--cfg CONFIG_COMPAT_32BIT_TIME", rust_record)
            self.assertIn("--target=armv7-unknown-linux-gnueabi", rust_record)
            self.assertIn(",+thumb-mode", rust_record)
            self.assertIn("rust/libcore.rmeta", rust_record)
            self.assertIn("rust/libcompiler_builtins.rmeta", rust_record)
            self.assertIn("vgettimeofday.c", helper_record)
            self.assertIn(str(SOURCE_C), helper_record)
            self.assertIn("-include", helper_record)
            self.assertIn("lib/vdso/gettimeofday.c", helper_record)
            self.assertNotIn("-DVDSO32_RUST_GETTIME", helper_record)
            self.assertIn(str(cc), helper_record)
            self.assertIn(str(objcopy), helper_record)
            self.assertEqual(note_command.read_bytes(), note_record)
            self.assertEqual(note_object.read_bytes(), note_contents)

            c_objects = build(False, thumb=True)
            self.assertEqual(c_objects, {"note.o", "vgettimeofday.o"})
            c_last = commands.read_text()
            self.assertIn("vgettimeofday.c", c_last)
            self.assertNotIn("vgettimeofday.rs", c_last)
            self.assertEqual(note_command.read_bytes(), note_record)
            calls = [json.loads(line) for line in log.read_text().splitlines()]
            cc_calls = [call[1:] for call in calls if call[0] == "cc"]
            note_calls = [call for call in cc_calls if any(arg.endswith("/note.o") for arg in call)]
            gettime_calls = [call for call in cc_calls
                             if any(arg.endswith("/vgettimeofday.o") for arg in call)]
            helper_calls = [call for call in cc_calls
                            if any(arg.endswith("/vgettimeofday-c.o") for arg in call)]
            self.assertTrue(note_calls)
            self.assertTrue(all(call[-1].endswith("note.c") for call in note_calls))
            self.assertEqual(len(gettime_calls), 2)
            self.assertTrue(all(call[-1].endswith("vgettimeofday.c") for call in gettime_calls))
            self.assertEqual(len(helper_calls), 1)
            self.assertTrue(helper_calls[0][-1].endswith("vgettimeofday.c"))
            objcopy_calls = [call[1:] for call in calls if call[0] == "objcopy"]
            self.assertEqual(len(objcopy_calls), 1)
            objcopy_record = objcopy_calls[0]
            for option in (
                    "--globalize-symbol=__cvdso_clock_gettime",
                    "--globalize-symbol=__cvdso_clock_getres",
                    "--globalize-symbol=__cvdso_clock_gettime32",
                    "--globalize-symbol=__cvdso_clock_getres_time32",
                    "--globalize-symbol=__cvdso_gettimeofday",
                    "--localize-symbol=__vdso_clock_gettime64",
                    "--localize-symbol=__vdso_clock_getres_time64",
                    "--localize-symbol=__vdso_clock_gettime",
                    "--localize-symbol=__vdso_clock_getres",
                    "--localize-symbol=__vdso_gettimeofday"):
                self.assertIn(option, objcopy_record)
                self.assertIn(option, helper_record)
            self.assertEqual(sum(call[0] == "rustc" for call in calls), 3)


class Arm64Vdso32RustElfTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rustc = rust_command()
        cls.library = rust_library_source(cls.rustc)
        if not (cls.library / "core/src/lib.rs").is_file():
            raise unittest.SkipTest("Rust source component is required to compile 32-bit core metadata")
        if shutil.which(shlex.split(os.environ.get("READELF", "readelf"))[0]) is None:
            raise unittest.SkipTest("readelf is required for ARM ELF attribute checks")
        if shutil.which(shlex.split(os.environ.get("NM", "nm"))[0]) is None:
            raise unittest.SkipTest("nm is required to inspect exported ARM symbols")

    def test_real_rust_object_matches_c_exports_and_arm_attributes(self):
        c_source = SOURCE_C.read_text()
        c_symbols = set(re.findall(r"\b(?:int|void)\s+((?:__vdso|__aeabi)_[A-Za-z0-9_]+)\s*\(", c_source))
        compat_block = re.search(r"(?s)#ifdef CONFIG_COMPAT_32BIT_TIME(.*?)#endif", c_source).group(1)
        compat_symbols = set(re.findall(
            r"\b(?:int|void)\s+((?:__vdso|__aeabi)_[A-Za-z0-9_]+)\s*\(", compat_block))

        with tempfile.TemporaryDirectory(prefix="arm64-vdso32-rust-elf-") as temporary:
            work = Path(temporary)
            for thumb in (False, True):
                metadata_dir = work / ("thumb" if thumb else "arm")
                core, builtins, features = rust_metadata(self.rustc, self.library, metadata_dir, thumb)
                for compat_time in (False, True):
                    with self.subTest(thumb=thumb, compat_time=compat_time):
                        output = metadata_dir / ("vgettimeofday-time32.o" if compat_time else "vgettimeofday-time64.o")
                        depfile = output.with_suffix(".d")
                        args = [*self.rustc, "--crate-name", "vgettimeofday", "--edition=2021",
                                "--crate-type", "rlib", "--target=" + TARGET, "--sysroot=/dev/null",
                                "--extern", "core=" + str(core), "--extern", "compiler_builtins=" + str(builtins),
                                *(["--cfg", "CONFIG_COMPAT_32BIT_TIME"] if compat_time else []),
                                "-Zcrate-attr=no_std", "-A", "non_camel_case_types", "-Cpanic=abort",
                                "-Copt-level=2", "-Crelocation-model=pic", "-Ctarget-feature=" + features,
                                "--out-dir", str(metadata_dir), "--emit=dep-info=" + str(depfile),
                                "--emit=obj=" + str(output), str(SOURCE_RUST)]
                        checked(args, env={**os.environ, "RUSTC_BOOTSTRAP": "1"})

                        header = checked([*shlex.split(os.environ.get("READELF", "readelf")), "-hW", str(output)])
                        self.assertIn("Class:", header)
                        self.assertRegex(header, r"(?m)^\s*Class:\s+ELF32$")
                        self.assertRegex(header, r"(?m)^\s*Machine:\s+ARM$")
                        flags_match = re.search(r"(?m)^\s*Flags:\s+(0x[0-9a-fA-F]+)", header)
                        self.assertIsNotNone(flags_match)
                        elf_flags = int(flags_match.group(1), 16)
                        self.assertFalse(elf_flags & 0x400, "ELF ARM hard-float ABI flag must remain clear")
                        self.assertEqual(elf_flags & 0xff000000, 0x05000000,
                                         "ELF ARM EABI version is not EABI5")

                        attributes = checked([*shlex.split(os.environ.get("READELF", "readelf")),
                                              "-AW", str(output)])
                        self.assertRegex(attributes, r"(?m)^\s*Tag_CPU_arch:\s+v8$")
                        self.assertNotRegex(attributes, r"Tag_FP_arch|Tag_ABI_VFP_args")

                        symbols = read_elf_symbols(output)
                        expected = c_symbols if compat_time else c_symbols - compat_symbols
                        actual = {name: value for name, value in symbols.items()
                                  if name.startswith(("__vdso_", "__aeabi_unwind_cpp_pr"))}
                        self.assertEqual(set(actual), expected)
                        for value in actual.values():
                            self.assertEqual(value & 1, int(thumb), "ARM/Thumb function symbol bit disagrees with config")


if __name__ == "__main__":
    unittest.main()
