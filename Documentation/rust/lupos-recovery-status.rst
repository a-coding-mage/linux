Lupos Rust recovery and validation checkpoint
===========================================

This branch contains an incomplete migration checkpoint, not a release or a
claim that all Linux tests pass. Earlier raw build/test artifacts became
unavailable when the execution workspace was replaced on 2026-10-02.

Build matrix and layout repairs (2026-12-26)
--------------------------------------------

All admissible owners (177, including the default-off ones) now build, link and
boot together on x86-64, as do the default set and arm64. This covers the
owners that Kbuild can select. It does not cover the bulk ``.rs`` files that no
makefile references, nor the owners still held by ``depends on BROKEN``,
``compile_error!`` or ``$(error)``; no hold was removed.

* Kconfig now carries the restrictions that the owner makefiles enforced with
  ``$(error)``. ``RUST_NATIVE_POLICY_SUPPORTED`` describes where the IR-merging
  owners can be built; elsewhere the original C is selected. With the stack
  protector on, that means x86-64 SMP and a Clang that reads rustc's LLVM IR
  (LLVM >= 19 for rustc 1.85.1). ``RUST`` and ``KMSAN`` exclude each other.
* bindgen drops the tagged anonymous member that ends ``struct ns_common``, so
  the structure and everything embedding it had wrong sizes or offsets in Rust.
  ``rust/bindgen-include`` corrects the header for bindgen, and
  ``rust/bindings/lib.rs`` asserts the size. The repair script
  ``kernel/pid_bindings_adjust.pl`` is no longer needed.
* Options that turn C functions into inline stubs (PRINTK, SYSFS, MEMCG,
  MULTIUSER, COMPACTION, vsyscall emulation) broke several owners.
* Without X86_KERNEL_IBT, objtool checks each object separately and needs the
  owners' ``__noreturn`` leaves in ``noreturns.h``. It also did not recognize
  rustc's division and remainder by zero panics.

Results against a matched all-C control (all owners selected): 625 KUnit
entries pass and 17 skip on both; the 20 mm and 13 pidfd kselftests have the
same outcomes; exports match except three KUnit-only ``lupos_panic_seq_buf_*``
symbols and Rust's own. Random configurations (seeds 101-108) and ones without
huge pages, IBT, PRINTK/SYSFS, TMPFS or SHMEM build the owner directories with
no symbol that C defines missing. arm64 passes 549 KUnit cases and skips 15
with 4K, 16K and 64K pages.

Open: the arm64 16K-page kernel stops after KUnit, before it starts init, under
QEMU 8.2.2; the all-C kernel stops at the same place. ``boot_kernel.py``
rejects a printk replay whose record had not started printing. That happens in
C kernels too, but more often with the Rust owners; the warning path performs
the same steps in the same order, so timing is the likely but unproven cause.

BPF programs cannot attach to functions owned by Rust.

Scheduler owner (2026-12-27)
----------------------------

``CONFIG_RUST_SCHEDULER`` (x86-64 SMP, default off) builds the scheduler from
Rust in place of ``core.o``, ``fair.o``, ``build_policy.o`` and
``build_utility.o``. The four share private symbols, so one option replaces all
of them; it and ``kernel/sched/rust_scheduler.mk`` replace the 52 per-file gates,
which could only report an error. The Rust objects have the native stack
protector and are checked by ``scripts/rust-core-stack-policy.pl``. Macro, inline
and assembly primitives remain in C leaves beside each owner. KASAN, KCSAN, CFI,
the function tracer, KSTACK_ERASE and PRINTK_INDEX are excluded by Kconfig.

Repairs made while testing against C:

* ``guard(raw_spinlock_irq)`` counts IRQ disabling, ``raw_spin_lock_irq()`` does
  not. The CFS period timer mixed the two, which unbalanced the count on every
  quota refresh; the other sites used the uncounted form.
* TIF_POLLING_NRFLAG was never seen, so polling idle CPUs were sent an IPI.
* ``preempt_disable_ip`` needs the caller of ``preempt_count_add()``, so Rust now
  reads the return address instead of a C leaf.
* The SCX enums were missing from BTF. BPF schedulers then read
  ``SCX_SLICE_DFL`` as 0 and ran with 1ns slices.

Results against C kernels of the same configuration, with 4 CPUs: policy,
deadline, nice, affinity, balancing, fork, futex and cgroup checks, and the 20 mm
and 14 pidfd kselftests, have the same outcomes. CPU hotplug, policy, cpuset,
quota, membarrier and core-scheduling stress passes, also with lockdep and
PREEMPT_RT. All 34 results of the sched_ext kselftests pass. Exported symbols
match. ``x86_64`` kernels with lockdep, PREEMPT_RT and most scheduler options off
build and boot.

``scripts/rust-native-inline.pl`` lets Clang inline the C leaves into their Rust
owner, as it does in C: a leaf's LLVM IR is linked in as available_externally
bodies. Leaves with private state are left out. ``core.o`` keeps 69 of 1380 leaf
calls.

Speed, median of 7 runs in a 4-CPU VM, against C: pipe round trip 3% slower on one
CPU (27% before inlining) and up to 4% across two (11%), ``sched_yield()`` 4% slower
(27%), fork and wait 3 to 6% slower, hackbench within 2%.

Translated files that compile are not therefore correct. ``lib/lwq.rs`` had a
spinlock of size zero and ``mm/maccess.rs`` did not handle faults; both are
rewritten, as is ``kernel/printk/printk_safe.rs``, and are on by default.
``lib/usercopy.rs`` still does not handle faults and is not built. ``lwq`` passes
the test in ``lib/lwq.c``. The new ``MACCESS_KUNIT_TEST`` passes on C and Rust. The
kdb path of ``vprintk()`` and arm64 are untested for these three.

Five computational C files are replaced and on by default: ``kernel/bpf``
``tnum`` and ``cnum``, ``crc-ccitt``, ``arc4`` and ``memneq``. The last three need
their library built in.

``CONFIG_RUST_MPILIB`` replaces 19 C files of ``lib/crypto/mpi``, which RSA and
Diffie-Hellman use; ``mpicoder.c`` stays in C. It needs ``MPILIB=y``. A host fuzzer
that runs both libraries found no difference in 607 million comparisons,
including aliased operands and failing allocations. The kernel self-tests of
``rsa-generic``, ``pkcs1(rsa-generic,sha256)`` and ``dh-generic`` pass. On the host,
2048 and 4096-bit exponentiation takes about 40% less time than the C. The Rust
differs from the C on purpose in three places:

* ``mpi_powm()`` with a result that is also the base or the exponent, and too
  small: C writes to the old space and returns a freed pointer. No caller in the
  tree does this.
* ``mpihelp_mul()`` frees its temporary space when an allocation fails.
* ``mpi_powm()`` with exponent 0 sets the size after the allocation succeeded.

Nine more files of ``lib/crypto`` are replaced and on by default: ``sha1``,
``sha256``, ``sha512``, ``md5``, ``blake2b``, ``blake2s``, ``chacha-block-generic``,
``utils`` and ``hash_info``. The hashes share ``merkle_damgard.rs``. A
``*_helpers.c`` file keeps the choice of the assembly code for the processor. The
pre-boot code (``arch/x86/purgatory``) still uses ``sha256.c``. A host fuzzer that
compares the state after every step found no difference in 300 million
comparisons, and the KUnit tests of the hashes pass. Generic SHA-256, used where
the assembly code cannot run, is about 10% slower than the C; the others are
between 3% slower and 17% faster.

Eight small files of ``lib`` are replaced and on by default: ``xxhash``,
``crc/crc32-main``, ``clz_tab``, ``ucs2_string``, ``plist``,
``dynamic_queue_limits``, ``oid_registry`` and ``asn1_decoder``. The assembly
code for CRC32, the generated OID tables, the trace event of the queue limits and
the boot-time test of ``plist`` stay in C. ``decompress_unzstd.c`` and the EFI stub
still use ``xxhash.c``. A host fuzzer found no difference in 2.5 billion
comparisons, including the kernel's own ASN.1 programs on damaged certificates.
The CRC KUnit tests, the ``plist`` boot test and the X.509/PKCS#7 self-test
(``FIPS_SIGNATURE_SELFTEST``) pass. The Rust ASN.1 decoder prints the final error
message but not the C version's debugging trace of each operation, and it rejects a
reserved opcode at once, where the C reads its table of lengths out of bounds.
``native_list.rs`` has the ``list_head`` operations for later owners.

``kfifo``, ``generic-radix-tree``, ``interval_tree`` and ``crypto/gf128hash`` (GHASH and
POLYVAL) are replaced and on by default. Allocation, access to user memory, the
scatterlist and the choice of the assembly code stay in C. ``native_rbtree.rs`` has
the augmented red-black tree functions for later owners. A host fuzzer with failing
allocations and faulting user copies found no difference in 2.0 billion
comparisons. The KUnit tests of ``kfifo``, GHASH and POLYVAL pass, and the interval
tree test finds the same number of intervals as with the C. Inserting into and
removing from an interval tree is about 12% slower than the C.

The AES library ``lib/crypto/aes.c`` (the block cipher, ECB, CBC, CBC-CTS, CTR, XCTR,
XTS, GCM, CCM, CMAC, XCBC-MAC and CBC-MAC) is replaced by ``lib/crypto/aes.rs`` and on
by default (``CONFIG_RUST_CRYPTO_AES``, x86-64 and arm64, built-in only). The choice of
the assembly code stays in ``aes_helpers.c``; that file refuses to build if an
architecture adds an optimized mode that the Rust does not call. A host fuzzer found
no difference in 514 million comparisons and caught 31 of 31 deliberate mistakes.
Without AES instructions it is at most 3% slower than the C, and CTR is 15% faster. The KUnit
tests of the MACs, CCM and GCM pass, and a kernel with ``fips=1`` gets past the
start-up self-tests, which are in Rust too. arm64 is not built or tested.

``flex_proportions``, ``objpool``, ``iomap_copy``, ``logic_pio``, ``kernel/regset`` and
``mm/interval_tree`` (the reverse mapping trees) are replaced and on by default;
``iomap_copy`` and ``logic_pio`` only on x86-64. Locks, the allocator, access to user
memory and the inline ``objpool`` functions stay in C. A host fuzzer found no
difference in 1.9 billion comparisons and caught 50 of 51 deliberate mistakes; the
other one does not change the result. ``__fprop_add_percpu()`` takes about 1 ns
longer than the C, and the trees are within 3% or faster. Register sets, the notes
of a core dump, truncating a file with many mappings and the ``test_objpool`` module
give the same results as with the C. With ``DEBUG_ATOMIC_SLEEP`` that module warns
about ``vfree()`` with preemption disabled, with the C pool too. ``logic_pio`` is only
tested on the host, because nothing registers a range on x86.

``percpu_counter``, ``percpu-refcount``, ``cpu_rmap``, ``sg_pool``, ``fw_table``,
``bucket_locks`` and ``sys_info`` are replaced and on by default; the first three,
``fw_table`` and ``bucket_locks`` only on x86-64, and those that use CPU masks not with
``FORCE_NR_CPUS``. Locks, wait queues, RCU, allocation and CPU hotplug registration stay
in C, and so do the inline functions that get and put a reference.
``native_percpu.rs`` has the per-CPU instructions and the CPU masks for later owners,
``native_warn.rs`` has ``WARN_ON_ONCE()``. A host fuzzer that runs the real per-CPU
instructions found no difference in 3.3 billion comparisons and caught 72 of 73
deliberate mistakes; the other one does not change the result. An add that an
interrupt hits loses nothing. ``__percpu_counter_limited_add()`` takes about 1.5 ns
longer than the C, because it calls C to disable interrupts. tmpfs limits, memory
counts, CPUs that go offline, cgroups and ``io_uring`` rings give the same results as
with the C. ``cpu_rmap`` is only tested on the host, because the virtual machine has no
driver that uses it. The Rust per-CPU accesses do not have the ``DEBUG_PREEMPT`` check of
the C macros.

``radix-tree`` and ``idr`` (the IDR and the IDA) are replaced and on by default on
64-bit. The slab, the per-CPU pool of nodes with its lock, the lock of the IDA and
the allocation of its bitmaps stay in C. ``xarray`` is still C, and the IDA uses it.
``native_radix_tree.rs`` has the nodes and the iterators for both. A host fuzzer
compared all results and all node memory, also with small nodes (``BASE_SMALL``),
failed allocations and changes while the IDA is unlocked: no difference in 16
billion comparisons. It caught 79 of 90 deliberate mistakes; the other 11 do not
change a result that a caller can get. Readers without a lock found every entry
while a writer changed the height of the tree. ``test_ida`` passes, and process IDs,
System V IPC, inotify, ptys, POSIX timers, mounts, BPF maps and cgroups give the same
results as with the C. ``idr_find()`` takes about 0.5 ns longer than the C, and
allocating and freeing an ID of an IDA about 2 ns. The C leaks a bitmap of the IDA if
storing it fails because there is no memory for a node; the Rust does the same. The
Rust has not been built for arm64.

Two scheduler tests that failed now and then on both kernels were wrong: one
timed its two threads over different windows, the other stopped before the kernel
had paid back the time above ``cpu.max``. Corrected, all 23 tests pass in five of five
runs with the C and with the Rust scheduler.

``xarray`` is replaced and on by default on 64-bit (``RUST_XARRAY``). The slab, the
lock and RCU stay native in ``lib/xarray_helpers.c``. ``native_xarray.rs`` has the
entries and the operation state, which the IDA now shares, and
``native_radix_slots.rs`` the radix tree iterator. A host fuzzer compiles the original
file and compares results, states, nodes, allocations, locks and callbacks: 20 billion
comparisons are identical, with 64 and 16 slots per node and with and without
multi-index entries, and lockless readers of a tree that is resized and split never see
a wrong entry. Of 173 deliberate mistakes 162 are caught; the others do not change the
behaviour that callers can see, or are in one bound that was compared by eye. In QEMU
the original ``test_xarray`` module passes its 158,825,682 checks, and random file work on
tmpfs, tmpfs with huge pages and ext4, races with truncation, swap and refaults under a
memory limit give the same results on the C, the Rust and the Rust debug kernel. The
XArray with ``XA_DEBUG`` and arm64 are not tested. ``xa_store_range()`` up to the last
index does not end, in C and in Rust.

``sbitmap`` (the tags of block devices), ``genalloc``, ``group_cpus`` and ``devres`` are
replaced and on by default (``RUST_SBITMAP``, ``RUST_GENERIC_ALLOCATOR``,
``RUST_GROUP_CPUS``, ``RUST_DEVRES_IOMAP``). Allocators, locks, the topology, the lookup in
the device tree and what an architecture may define as a macro stay native in the
``*_helpers.c`` files. A host fuzzer compiles the original files and compares results,
memory, locks, messages and callbacks, with failed allocations: 3.6 billion comparisons
are identical, and 14 threads that take and free bits, on the C, the Rust and both
mixed, never get a bit twice. Of 136 deliberate mistakes 127 are caught; six of the others do not change a
result and three only matter in a race, and were compared by eye. In QEMU 24 processes do
I/O on ``null_blk`` devices with 1 to 130 tags, with each scheduler, with shared tags and
while the tags are resized: no hang, no lost tag, and the same map of queues to CPUs as
with the C. The Rust ``sbitmap`` is as fast as the C there. The Rust kernel as a whole
does 3 to 4 % fewer requests per second than the C kernel with ``mq-deadline`` and
``kyber``, also with the C ``sbitmap``, so an earlier replacement causes this; which one is
not known. ``genalloc`` and ``devres`` are only compared on the host and used by drivers at
boot, and none of the four has been built for arm64.

``nlattr`` (netlink attributes) and ``kobject`` (the objects behind sysfs) are replaced and
on by default (``RUST_NLATTR``, ``RUST_KOBJECT``). The functions with a variable number of
arguments, such as ``kobject_add()``, stay thin C in ``lib/kobject_helpers.c`` because
stable Rust cannot define them; allocators, locks and messages are native too.
``lib/native_refcount.rs`` has the inline functions of ``refcount_t`` for later files. A host
fuzzer sends random attributes through random policies, and builds random trees of
objects with failed allocations and failed sysfs calls: 32 billion comparisons of results,
messages, calls and freed memory are identical. Of 170 deliberate mistakes 165 are caught;
three of the others do not change a result and two only matter when a name changes while its
path is read. In QEMU 48,000 random netlink messages get the same errors, messages and
offsets as from the C kernel, and so do the policy dumps; devices are renamed, moved
between network namespaces, and created and removed by 12 processes at once with one uevent
for each step. One difference is deliberate: a type without a ``namespace`` function under
a parent with namespaces is a ``BUG()`` instead of a call through a null pointer. Not built
for arm64.

``osq_lock``, the slow paths of ``qrwlock``, ``semaphore`` and ``rcu/sync`` are replaced and
on by default (``RUST_OSQ_LOCK``, ``RUST_QRWLOCK``, ``RUST_SEMAPHORE``, ``RUST_RCU_SYNC``).
Spinlocks, wait queues, task states and tracepoints stay native in the ``*_helpers.c``
files. On the host 1.3 billion comparisons are identical, and threads that use the C and
the Rust on the same queue or rwlock at once never break the exclusion. Of 85 deliberate
mistakes 77 are caught; four of the others do not change the behaviour, three only matter
in a rare race between spinners that give up and were compared by eye, and the last one,
the order when a waiter in the middle gives up, is checked in QEMU. There a test module and
``locktorture`` (rwlocks, mutexes, rwsems, percpu rwsems) find no failure on the C, the
Rust and the debug kernel, and the speed is the same. Not built for arm64, and
``osq_lock`` is not tested with a hypervisor that reports preempted CPUs.

``percpu-rwsem``, ``async``, ``tsacct`` and ``kernel/dma.c`` are replaced and on by default
(``RUST_PERCPU_RWSEM``, off with ``DEBUG_LOCK_ALLOC``, ``RUST_ASYNC``, ``RUST_TSACCT``,
``RUST_ISA_DMA_CHANNELS``). Locks, workqueues, IDs, CPU time, messages and ``/proc/dma``
stay native in the ``*_helpers.c`` files. On the host 1.9 billion comparisons are identical,
with tasks that a deterministic scheduler switches at any point, and all 136 deliberate
mistakes are caught. In QEMU a test module, taskstats, process accounting and
``locktorture`` give the same results on the C, the Rust and the debug kernel. The slow
path for readers first took twice as long as in C, because ``fence(SeqCst)`` is ``mfence``
on x86; ``lib/native_barrier.rs`` has the instruction of the kernel instead, also for
``sbitmap``, and the time is now the same within 4%. Not built for arm64.

``kernel/iomem.c``, ``kcmp``, ``kernel/extable.c`` and ``utsname`` are replaced and on by
default (``RUST_MEMREMAP``, ``RUST_KCMP``, ``RUST_KERNEL_EXTABLE``, ``RUST_UTS_NS``). The
entry of the system call, references, permissions and page tables stay native in the
``*_helpers.c`` files. On the host 9.2 billion comparisons are identical, and 116 of 117
deliberate mistakes are caught; the last one, the ``BUG()`` for a null namespace, was
compared by eye. In QEMU the same 36 checks pass on the C, the Rust and the debug kernel.
Not built for arm64.

``rcu_segcblist``, the callback lists of RCU and SRCU, and the spreading of interrupts in
``kernel/irq/affinity.c`` are replaced and on by default (``RUST_RCU_SEGCBLIST``,
``RUST_IRQ_AFFINITY``). The allocator, masks and warnings stay native in the
``*_helpers.c`` files. On the host the long runs make over 5 billion identical
comparisons, which also check that every length matches its list. Of 106 deliberate
mistakes 101 are caught; the other five do not change the behaviour. In QEMU a test module
(480,000 callbacks while CPUs go away) and ``rcutorture`` for ``rcu``, ``srcu`` and
``srcud``, with CPU hotplug, barriers and, for ``rcu``, switching of the offloading, find
no failure on the C, the Rust and the debug kernel, and the interrupts are spread
identically. Not built for arm64.

``kernel/irq/migration.c``, ``kernel/irq/resend.c`` and ``itimer`` are replaced and on by
default (``RUST_IRQ_MIGRATION``, ``RUST_IRQ_RESEND``, ``RUST_ITIMER``). Masks, locks, the
tasklet, tracepoints and the entries of the system calls stay native in the
``*_helpers.c`` files. On the host 1.4 billion comparisons are identical, with values that
change whenever a lock is free, and 133 of 135 deliberate mistakes are caught; the other
two do not change the behaviour. In QEMU a test module with its own interrupt chip, moves
of the interrupt of the serial port and the timers for 64-bit and 32-bit system calls pass
on the C, the Rust and the debug kernel. Not built for arm64.

The base is Linux 7.3. ``kernel/irq/autoprobe.c``, ``kernel/irq/spurious.c``,
``kernel/irq/devres.c``, ``uid16`` and ``exec_state`` are replaced and on by default
(``RUST_IRQ_AUTOPROBE``, ``RUST_IRQ_SPURIOUS``, ``RUST_IRQ_DEVRES``, ``RUST_UID16``,
``RUST_EXEC_STATE``). Locks, messages, the poll timer and the entries of the system calls
stay native in the ``*_helpers.c`` files. There is no comparison on the host for these. In
QEMU a test module with its own interrupts, the 16-bit system calls of a 32-bit program and
the dumpable mode give the same output on the C, the Rust and the debug kernel. The part of
``devres.rs`` for generic interrupt chips is not built by any tested configuration. Not
built for arm64.

Dynamic POSIX clocks, the simple profiler, ``kernel/compat.c``, ``kernel/ksysfs.c`` and
``kernel/utsname_sysctl.c`` are replaced and on by default (``RUST_POSIX_CLOCK``,
``RUST_PROFILE``, ``RUST_COMPAT``, ``RUST_KSYSFS``, ``RUST_UTSNAME_SYSCTL``). Tables, file
operations, locks, access to user space and the entries of the system calls stay native in
the ``*_helpers.c`` files. There is no comparison on the host for these. In QEMU a test
module with its own clock and a program with 32-bit system calls give the same output on
the C, the Rust and the debug kernel, and ``profile=2`` counts ticks on all three. Not
built for arm64 or with ``CONFIG_UEVENT_HELPER``.

Batch 22 moves ``kernel/time/sleep_timeout.c``, ``kernel/nscommon.c`` and
``kernel/time/ntp.c`` (``RUST_SLEEP_TIMEOUT``, ``RUST_NSCOMMON``, ``RUST_NTP``).
A host comparison of ``ntp`` against the C file, about 3.8 billion values in
each process for HZ 100, 250 and 1000, found no difference; 358 of 377
deliberate mistakes were caught and the rest were checked by eye. A module that
checks sleeping against the clock (41 checks), the timer selftests (leap second
included) and ten namespace selftests pass on the C, Rust and debug kernels.
Four tests of ``ns_active_ref_test`` skip at random on both C and Rust, because
the child may exit before the parent opens its namespace. KUnit and the
scheduler tests pass on the Rust and debug kernels. Not run for this batch: the
distribution and sched_ext tests. Not built by any kernel configuration used:
the ``DEBUG_VFS`` part of ``nscommon`` and the ``NTP_PPS`` part of ``ntp`` (the
latter was compared on the host only).

The base is now Linux 7.3.11. The merge changed C files whose Rust versions are
the ones that are built, so each such change was ported by hand: the scheduler
and sched_ext, exit, fork, panic, nsproxy, kthread, boot and initramfs code,
``mm``, ``block``, ``ipc``, ``crypto``, io_uring, ksmbd, IP tunnels, IPv6 socket
options, SELinux and the sound timer. ``resolve_btfids`` now fails the build when a
name in a ``BTF_ID`` set has no BTF. Rust functions have none, so
``kernel/bpf/verifier.c`` leaves out the entries of functions that a ``RUST_*``
option provides. Those entries had no effect before either.

Checked on the C, Rust and debug kernels: KUnit, the 23 scheduler tests, the
module tests of batches 16 to 22 and the sched_ext selftests (32 pass, 1 skipped).
Hotplug stress passes on the Rust and debug kernels, and the distribution checks
(61) on the Rust one. GRE, ERSPAN and their IPv6 versions transfer data correctly.
403 SMB protocol subtests end the same with the C and Rust ksmbd files: 189 pass,
114 fail and 100 are skipped on both. A forced panic moves to the CPU chosen with
``panic_force_cpu``. Only compiled, not run: ``ip6gre_header()``, io_uring zero-copy receive, the
user-space sound timer and the changed SELinux code.

The next batch moves clock event devices (``kernel/time/clockevents.c``), the
periodic and one-shot tick (``tick-common.c``, ``tick-oneshot.c``) and the sysctl
handlers for values kept in jiffies (``jiffies.c``) to Rust. Locks, per-CPU data,
sysfs files and the jiffies clocksource stay in the ``_helpers.c`` file of each. A test
module compares conversions, state changes, event programming and sysctl values,
puts its own device in front of the timer of a CPU, unbinds it, takes its CPU
offline and freezes the tick on all CPUs. The C and Rust kernels give the same
results by default, with ``nohz=off highres=off``, ``nohz_full=0-2``,
``lapic=notscdeadline``, ``nolapic_timer`` and with the TSC deadline timer (the
last two without the module's own device, which cannot work there). The debug
kernel was compared in the default mode only. KUnit, scheduler, hotplug and the 61
distribution checks pass. On the debug kernel ``adjtime()`` sometimes ends up to a
second late, with the C tick code (26 of 120) as well as the Rust one (15 of 120),
so one check of the previous batch can fail there.

Open: the line-by-line review against C is not complete. The hotplug stress leaves out deadline tasks during CPU
offline, because the C scheduler with lockdep moves a throttled one to an offline
CPU (``dl_task_offline_migration()``) and hangs.

Integrated x86-64 build, boot and matched C controls (2026-11-23)
-----------------------------------------------------------------

The default-on owners added on 2026-10-03..05 had never been compiled
together. They now build, link and boot as one x86-64 kernel
(``x86_64_defconfig`` + ``kvm_guest.config`` + ``rust.config`` + KUnit),
with 74 upstream C units Rust-owned: page allocation, SLUB/slab_common,
memory faults, mmap/mremap/mprotect, vmalloc, memblock, rmap, vmscan,
migrate, compaction, vmstat, fork/exit/pid/kthread, softirq/panic, IRQ core,
init main/initramfs/version/task, x86 setup/e820/head64/mm init and the lib
providers. Build repairs were source-only and preserve C semantics: zone-family
vm_event bases, const casts at native macro operands, unconditional
PageLargeKmalloc, SLUB/vmstat/vmscan binding allowlists (named enums match
bindgen's mangled names), ``__noreturn`` on the SLUB OOM panic leaf, a bindgen-
evaluable ``__read_mostly`` metadata array, and the established crate lint
header on the Oct 5 mm owners. Nominal extern-declaration clashes between
bindgen type universes are allowed per module; their C prototypes are identical.

Thirteen former source-only owners are admitted and default on: task_work,
notifier, ucount, cred, groups, umh, nsproxy, nstree, user accounting,
smpboot, stop_machine, irq_work and freezer. Their native companions follow
the original object's link position, so initcall order is unchanged. Rust
objects carry no ftrace entry instrumentation, so notify_die stays notrace.
capability_boot stays held: capability.rs does not yet export the complete
capability.o API to C.

Toolchain: rustc 1.85.1, bindgen 0.71.1 and QEMU 8.2.2 as pinned. The
native-policy owners link rustc LLVM 19 IR with clang IR, so CC needs LLVM
>= 19; these runs used Android NDK r29 clang/lld/llvm-link 21.0.0 with its
libclang, and system clang 18 for host tools. Pinned clang 19.1.7 builds
remain to be rerun.

Results, each compared with a matched all-C control that differs only in the
``RUST_*`` owner selectors:

* KUnit: 476 original C tests, 463 pass, 13 skip (CRNG not yet seeded,
  built-in-only kfree_rcu cases, perf/kprobe and debugfs options, benchmarks),
  0 fail. Per-test outcomes are identical to the C control, including after
  each admission batch. Console events are only KUnit's deliberate NULL
  dereference and the int_log zero-input warnings, as in C.
* Original mm kselftests (20 static binaries, unchanged sources): identical
  per-test outcomes to the C control. The remaining failures are
  environmental and reproduce in C: no ``/tmp`` for tmpfile(), no userfaultfd,
  THP or soft-dirty in this configuration, a 256 MiB guest for the 2 GiB
  mremap cases, and PROC_MEM_FORCE_PTRACE for the /proc/self/mem write.

An extended configuration adds THP, userfaultfd (selecting the Rust
userfaultfd owner), KSM, soft-dirty, anonymous VMA names, debugfs and user
namespaces; it also builds and boots. A static helper run first mounts sysfs,
debugfs and a tmpfs ``/tmp`` for the unchanged tests, with busybox
``/bin/sleep`` and ``pidfd_exec_helper`` in the initramfs. Against its matched
C control:

* 20 original mm kselftests: identical per-test outcomes, including
  uffd-unit-tests (101 pass), pagemap_ioctl (118), cow (210), guard-regions
  (73), soft-dirty (17) and merge (25). The one differing line is a passing
  transact_test's timing-dependent "extra pages" count.
* 13 original pidfd kselftests: identical, 78 pass and 1 skip on both,
  covering fork/exit/pid, credentials, setns, ucounts and pidfs.

New lib owners translated from the bulk sources and selected by default:
siphash (``RUST_SIPHASH``), ratelimit (``RUST_RATELIMIT``) and prandom
(``RUST_RANDOM32``). Each keeps its exports, including prandom_warmup's
``EXPORTED_FOR_KUNIT_TESTING`` namespace, with native leaves only for
architecture loads, locks/atomics, warnings, printk and per-CPU access. Their
original siphash, lib_ratelimit (with the concurrent stress case) and prandom
KUnit suites pass. Guest runs use ``-accel kvm`` ahead of the runner's TCG
fallback; every Rust/C pair uses the same accelerator.

Open: arm64 and other architectures for the new owners, CFI/RANDSTRUCT
configurations, the 67 default-off owners in a combined build, libcap-dependent
namespace/clone3 suites, and broader original suites. The bulk usercopy.rs
reads user memory without exception-table protection and must not be admitted
as is.

Further lib owners (2026-11-23, continued)
------------------------------------------

Twenty-seven more ``lib/`` units are Rust-owned and selected by default. Each was
written from its unchanged C unit, not taken from the bulk ``.rs``, several of
which were stubs or wrong (cpumask's per-CPU cursor had become one global;
kstrtox's narrowing helpers shadowed their own names). Exports, namespaces and
``__read_mostly``/``.init.text`` placement match the C units:

* string (``RUST_STRING``, x86-64): the routines asm/string_64.h does not
  supply, as a ``#![no_builtins]`` crate, the counterpart of the C unit's
  ``-ffreestanding``. ``load_unaligned_zeropad()`` keeps its exception-table
  fixup in ``lib/string_native.c``.
* kstrtox, seq_buf (C-variadic ``seq_buf_printf()`` and ``VaList``
  ``seq_buf_vprintf()``, admitted per object like ``RUST_PANIC`` and pinned to
  rustc 1.85.1), string_helpers (``!FORTIFY_SOURCE``), find_bit, bitmap and
  bitmap-str (64-bit), klist, llist, cpumask (``!CPUMASK_OFFSTACK``),
  memcat_p, debug_locks, bust_spinlocks, is_single_threaded, net_utils and
  check_signature.
* timerqueue (with the rbtree insertion inlines), errseq, dec_and_lock,
  refcount, lockref (cmpxchg layout only), rcuref, once and extable (x86
  relative entries).
* kasprintf and dump_stack, C-variadic like seq_buf. kvasprintf() passes its
  own ``llvm.returnaddress`` to ``kmalloc_track_caller()``, the C unit's
  ``_RET_IP_``.
* bug (x86-64 relative, formatted, verbose bug table): ``report_bug()`` and
  the module bug list. The architecture's ``__warn_args()`` va_list
  reconstruction stays native. All 130 warnings of the test run produce the
  same reports as in C, including format arguments rebuilt from registers.

Native leaves are limited to macro/inline primitives: locks and lockdep
classes, kref/list/atomic inlines, per-CPU accessors, allocation macros with
their hooks, devres name strings, user copies and warning/BUG sites. C integer
semantics under ``-fno-strict-overflow`` use explicit wrapping arithmetic. The
new objects import no Rust panic paths except two zero-divisor remainders,
``cpumask_local_spread()`` and ``bitmap_fold()``, where C traps as well.

The original test set adds TEST_MEMCAT_P, SEQ_BUF, STRING_HELPERS, SCANF,
TEST_KSTRTOX, TEST_BITMAP, TEST_XARRAY, TEST_IDA, TEST_IOV_ITER, TEST_HEXDUMP,
MIN_HEAP, HASH, UTIL_MACROS, BITS, CRC_KUNIT and DEBUG_PLIST to the KUnit
configuration, enabled identically in the matched C control (which differs
only in ``RUST_*`` selectors). Results are identical, 640 result lines: 561
KUnit cases, 544 pass and 17 skip (benchmarks, CRNG, built-in-only and perf
cases), plus test_bitmap 391544/391544, XArray 158825682/158825682, IDA
147403/147403, test_hexdump 1184/1184, test_memcat_p and test-kstrtox without
warnings. Console events are the deliberate KUnit NULL dereference, TEST_IDA's
128 intentional bad-free warnings and the int_log zero-input warnings, as in C.

Correction to an earlier owner: ``init/calibrate.rs`` took ``bindings::HZ``,
which bindgen resolves to the uapi value 100 rather than ``CONFIG_HZ``. The
preset-lpj path printed "537.60 BogoMIPS" where C prints "5376.00", and
``DELAY_CALIBRATION_TICKS`` was wrong on the measured path. A Clang-evaluated
``LUPOS_CALIBRATE_HZ`` enum, the ``LUPOS_SCHED_HZ`` pattern, now supplies the
configured HZ; the boot line matches C.

One run's lib_ratelimit stress case timed out after the host suspended for 18
minutes mid-test (host journal ``PM: suspend entry``/``exit``); two immediate
reruns of the same image pass, as does the C control. Timing figures from
these runs are not performance results: the host was on battery under the
powersave governor, and only back-to-back Rust/C runs are comparable.

Current recovery and configured-build repairs (2026-10-03)
-------------------------------------------------------

The source through ``f7d46b59baeecce2bd7b1559ef600d8d45491af6`` is preserved
on both the translation and recovery branches. A second execution-workspace
replacement on 2026-10-03 made the latest local build tree and its raw build
log unavailable before their archive completed. Earlier externally saved
receipts remain historical evidence for their pinned source and configuration.
They do not establish acceptance of the current tree.

The first required-owner build at f7d46b5 was observed to finish with make
status 2 and nine compiler diagnostics in fork, panic and exit. No full link,
boot or original-C runtime result was obtained. Its source-repair archive was
saved before the replacement and recovered with the exact SHA256
``532252ee07933a2975de2d911772d6b5f644c4a4624083a1fb0f58ccee5f2978``.

The recovered repairs expose configured unsigned MM-CID and page-type constants,
use the actual u8 RCU field representation, fix the panic callback return and
static name, and retain the SYSCTL_ONE symbol-plus-four relocation without
invalid constant in-bounds arithmetic. Exit bindings reuse the native namespace
union layout repair and remove flexible-DST generation from opaque records.
Existing layout assertions remain enabled and additional native checks are
added. Original C implementations, tests, compiler flags and warning policy
are unchanged. The repaired tree requires a fresh build and runtime validation.

The requested target is Rust production ownership. Any remaining C production
implementation is an explicit migration gap; partial replacement builds below
are scoped diagnostic evidence, not the completed target.

Recovered source
----------------

Commit ``e44de5c4cfd292667d42c66446fdda615699fca8`` restored the exact saved
twelve-provider patch on base ``81bb5d6483714efb4cee248d4fdb703c592723d2``.
The patch ``lupos-twelve-provider-source-20261001T1015Z.patch`` has 912,558 bytes
and SHA256 ``dbbfdebe23e115df74a00cc84b4e8c554bc45e15fe8531bdc4a0d1e9aa80510e``.
Its 167 target source blobs, modes and complete diff blocks were verified.
The original C implementations and tests are preserved.

Fresh build verification
------------------------

The restored e44de5c feature configuration passed the original ``vmlinux``,
``modules``, ``bzImage`` and ``usr_gen_init_cpio`` targets. An exact repeat
performed no compile, link or generation work and retained artifact hashes.
All twelve restored providers have actual Rust compiler command records,
matching source hashes, unique archive membership and representative final
symbols. This is a mixed Rust/C/assembly feature profile. The separate stock
x86_64 LLVM defconfig reference has Rust disabled.

The configuration retains stock debug-info, BTF and module-version choices.
It does not validate disabled features, other architectures or every Rust
selector. Subsequent source-specific original-C checks are recorded below. Historical
test reports are not current results, and disabled domains remain unvalidated.

A boot-only smoke check of commit 84a15dcc reached Bash PID1, mounted the guest
filesystems, identified genuine runtime tools and powered down with QEMU exit 0.
The pinned image and complete serial/terminal evidence were recorded. This
establishes startup/shutdown only, not original-C runtime-suite acceptance.

Scheduler deadline correction
-----------------------------

Commit ``aedd84a1decd32a6097c6878cdb1ed9123b6ffdd`` corrects a configured
constant discrepancy. ``CONFIG_HZ=1000`` evaluates to 1000 in the original C
kernel headers, while the old bindgen bare ``HZ`` constant was 100 from
userspace ABI headers. Rust now uses a Clang-evaluated ``LUPOS_SCHED_HZ`` enum
derived from the explicit kernel jiffies header.

Configured C/Rust compile checks and a stale-value negative control pass.
The separate corrected kernel passed the same four original targets and an
exact no-op repeat. The real Rust object and final linked kernel contain the
1000-tick addition after the jiffies call. Source ownership and the unchanged
``CONFIG_HZ=1000`` are recorded. Original compiler warnings and overflow checks
remain enabled. Original C-source runtime tests and matched controls remain
pending; supplemental macro probes are not alternate kernel configurations.

Reconstructed AH6 provider
--------------------------

``net/ipv6/ah6.rs`` is a new reconstruction from the retained original C unit,
not byte-identical recovery of the unavailable later implementation. The
opt-in ``RUST_INET6_AH`` selector preserves the original ah6.o/ah6.ko module
identity. Packet processing, callbacks, state lifetime and registration policy
are in Rust; dedicated wrappers expose configured C declarations and header
macros/inlines. The original C provider remains available as the control.

Private configured bindgen, C-helper/Rust compilation and relocatable-link
checks pass. The audit compares 103 C/Rust layout values and 24 callback-table
relocations from real ELF objects, including const/mutable placement and
builtin metadata/init/exit linkage. Explicit wrapping arithmetic preserves C
semantics while Rust overflow checks remain enabled. No unresolved AH6 helper
or panic/unwind references remain in the combined object.

These private checks are supplemental. Native built-in and MIP6=n module
profiles at commit ``52764ae84c20231e5d8a12719da1d769861cebac`` passed the four
original targets and exact no-op checks. Actual compiler, archive, module,
callback, typed loader-hook and metadata ownership was verified. In the matched
module pair, the effective config differs only in RUST_INET6_AH; other selected
Rust providers stay enabled. Fourteen non-AH6 modules, including both original-C
kernel test modules, are byte-identical. Only ah6.ko is the expected difference.

Both providers pass four original-C nettest client/server flows (TCP/UDP, both
directions) in the same new IPv6 transport-mode topology. A separate
supplementary original-C UDP workload checks every byte, count and length of
ten 1300-byte datagrams per direction. Original source, Makefile/compiler-option
records, C binaries and adapter bytes match. Each fresh 4 GiB/eight-vCPU TCG
guest retained the original 45-second limit, complete logs, process exits,
positive AH counters, namespace cleanup and QEMU exit 0. The first incomplete
logging run is retained separately and is excluded from accepted results.

Paired runtime archive SHA256:
``54610ee5cacb55e58320b4f2282b1e39352f52b00ae8f1bb51d2b1b5e5bd5438``.
Common original-source manifest:
``7867d1197fa1fa5e6d47eea9f67bd48a9a19d384c71dc4f639f6cbf6797fc7f4``.
Common compiler manifest:
``bda33e24be680a7137aa95148b63a1b8a5282e7055b46e39f8c5871af357b66a``.

These are scoped original-C program checks, not complete upstream networking
or UDP GSO/GRO suites. They do not prove TCP payload integrity, explicit final
module unload, every async/error branch, ESN, MIP6/HAO or extension headers.
Selected original kmod validation is recorded separately as it completes.
Strict module DWARF/CFI/BTF and other architectures remain pending. Later GRE
and scatterlist source changes are not attributed acceptance of this earlier
frozen image; no historical AH6 execution is reused.

Reconstructed NFSv4 file operations
----------------------------------

``fs/nfs/nfs4file.rs`` is a new reconstruction from the unchanged original C
unit, selected by ``RUST_NFS4_FILE``. File open/flush/lease, conditional NFSv4.2
COPY/seek/allocation/clone and SSC lifetime/registration are implemented in Rust.
Configured declarations and narrow macro/inline wrappers preserve the C ABI.

Private configured probes compile both the original NFSv4.2-off profile and a
separate on overlay. Bindgen, strict C/Rust compilation, relocatable linking,
read-only operation-table bytes and all table callback relocations match the
original C comparison (14 off, 17 on). Canonical compiler flags remain intact;
the probes do not replace full Kconfig/Kbuild or runtime tests.

The unchanged original ``guard-regions.c`` builds through its own Makefile with
no flag changes; only its test listing has run. Applicable tests can execute on
a guest NFS mount. Native NFSv4.2-off Kbuild, no-op and final operation-table
ownership checks have passed. Configured variants, CFI/FSCACHE, actual mounts, original-C runtime tests and matched controls remain pending. COPY,
SSC, clone and seek require distinct coverage; the selected guard tests do not
prove those operations. No old unavailable NFS candidate result is reused.

Reconstructed ethtool coalesce provider
--------------------------------------

``net/ethtool/coalesce.rs`` is reconstructed from the retained C original behind
``RUST_ETHTOOL_COALESCE``. Policy tables, request callbacks, nested DIM profiles,
RCU updates and driver callback/error ordering remain Rust-owned. Binding
constants come from Clang-evaluated kernel declarations. Canonical Kbuild flags
are retained; no per-object function-section override is introduced.

Private configured binding/C-helper/Rust object and link checks passed, along
with the original C unit's compile-time support-bit assertions. Independent
source review found no additional discrepancy. Native Kbuild and exact no-op
passed, with actual Rust ownership and all constant-table bytes/final pointers
verified. A subsequent panic-import audit failed; its repair is described below.
Feature configurations and runtime behavior remain pending.

The original netdevsim coalesce test has 20 scalar and two adaptive-mode shell
assertions. Its unchanged sources, Makefile and runner are prepared, but the
test has not run. It must demonstrate real generic-netlink dispatch to the Rust
provider rather than ioctl fallback. No applicable original C userspace
coalesce assertion suite was found; these shell checks cannot be relabeled as
one. DIM profiles, error paths and other uncovered behavior remain explicit
coverage gaps. The original C netdevsim driver is only a test fixture.

Coalesce checked-arithmetic correction
-------------------------------------

The native build exposed eight add/multiply overflow-panic relocations in
``coalesce_reply_size``. This was emitted-object evidence, not an observed
runtime panic. The earlier private v2 harness omitted the kernel's
``-Coverflow-checks=y`` flag; adding only that flag reproduces all eight sites.
Those earlier probes must not be treated as full compiler-policy coverage.

The original C AST evaluates the formula as signed int after sizeof-to-int
conversions at ``nla_total_size``. Its canonical ``-fno-strict-overflow`` driver
flag produces frontend ``-fwrapv``. Valid primitive sizes are 8, 8 and 4, and
the actual compiled C function returns 520. Rust now widens intermediates to
i64, whose bounds cover the complete i32 primitive domain with the actual
profile count, then returns the valid original int result.

Replaying the exact saved Kbuild command with only private source/output path
substitutions reproduces the old gate failure and accepts the fixed object with
zero panic imports/relocations. Overflow checks, warning policy, original C
sources and tests are unchanged. The before object is retained as a negative
control. The fixed kernel has now passed the original four targets, exact no-op,
unchanged native table/ownership/import audits and the before-object negative
control. No original-C runtime pass is inferred from those build checks.

Reconstructed IPv6 GRE provider
-------------------------------

``net/ipv6/ip6_gre.rs`` is reconstructed from the complete retained C unit behind
``RUST_IPV6_GRE``. GRE, GRE TAP and IPv6 ERSPAN packet paths, tunnel lookup,
ioctl/netlink configuration, namespace lifetime and registration are implemented
in Rust. Generated declarations and narrow macro/inline, bitfield and compiler
metadata boundaries preserve the configured C ABI. Original C/tests remain intact.

Private canonical-command checks pass bindgen, strict C/Rust compilation and
relocatable linking for built-in and module modes. Original-C/Rust oracles match
192 size/alignment/offset values. Each mode's table audit matches 54 relocations
per C/Rust/combined object, complete scalar/null bytes, const/read-mostly placement
and module metadata. Actual module entry aliases call the Rust implementations.
No private-helper or panic imports remain; compiler-generated memmove is an
ordinary kernel dependency. Independent source review found no further mismatch.

These are supplemental object/ABI checks. Actual Kbuild/modpost/BTF, complete
feature configurations, runtime ownership and original C-suite acceptance remain
pending. The complete original BPF tunnel and tc_tunnel runners, compiled through
their original Makefiles with supported tools, are required with matched C
controls. No historical GRE execution result is reused by this reconstruction.

Scatterlist arithmetic boundary corrections
------------------------------------------

The existing Rust scatterlist owner now preserves C's signed-count wrapping
under the kernel's ``-fno-strict-overflow`` semantics. Its DMA entry counter
checks the nonzero divisor only when an entry is actually visited, so an empty
list returns zero as the C implementation does. Four extraction budgets now
preserve the C size_t subtraction before conversion back to ssize_t.

The actual saved Rust compiler command was replayed with only source/output
paths changed, keeping kernel overflow checks enabled. Both controls compile
without diagnostics. Original C AST and frontend records establish the
unsigned budget conversions and ``-fwrapv`` semantics. Scoped source/object
negative controls reject the old owner and accept the corrected owner. Six
arithmetic panic call sites disappear; 45 unrelated sites remain and are not
blanket-suppressed. Symbols, declarations, C sources and tests are unchanged.

These corrections cover representational and empty-input boundaries; no
ordinary production incident is claimed. Full native Kbuild and original-C
runtime acceptance of this change remain pending. The original C iov_iter
KUnit suite has 17 cases, including five scatterlist extraction cases, and is
the prepared kernel validation route. The separate 22-case host scatterlist
harness builds a C implementation and does not validate the Rust kernel owner.

Fresh selected kmod and host-build checks
----------------------------------------

The same frozen AH6 provider pair also passes original kmod cases 0005 and
0008 at their unchanged 45-second limits, with all 10 and 150 repetitions,
respectively. Original thread settings, trigger checks and test_result
assertions remain intact. No 180-second override was needed or used in these
new runs. Full serial output is retained for thread evidence when the bounded
post-test dmesg ring no longer contains every earlier repetition.

The genuine Debian kmod 34.2 version string exposed an integer-parsing problem
in the unchanged upstream shell guard. Signed official kmod 30 and its matching
libkmod2 satisfy that guard without test edits or output masking; identical
small dependency/depmod layers were applied to both guests. Module binaries and
original tests remain unchanged. The 34.2 negative control is preserved.
Selected-case evidence archive SHA256:
``67b62611fa36a026cd6c764e9a04e6ef2873856a3818eaa844b8707b98fd0732``.
These two cases do not stand for the complete thirteen-case suite or prove
explicit final AH6 unload, all optional configurations or other architectures.

The separate ``rust-host-tools`` aggregate and its exact no-op repeat now pass.
Actual command/executable ownership identifies 58 selected Rust utility entry
points and two original-C decoder test executables linked to the Rust decoder.
Linked C helpers and system/crypto/DWARF libraries are recorded; this is not a
claim of entirely C-free host binaries. The initial native link failure for
libdw/libelf is preserved. Signed matching Debian development libraries and a
gendwarfksyms-only library-search adaptation resolve it without changing
optimization, overflow checks, original sources or test assertions.
Host-build evidence archive SHA256:
``e919defdd15e64cc745e2742c5f68706ea9d6628f1f8c52913dfd104d7b9fea0``.

No host-test execution is inferred from successful compilation. The declared
``rust-host-tests`` discovery includes kernel/module/runtime and supplemental
Python checks, not only these utilities. The original C decoder invocations
and broader test side effects are being audited. The real historical baseline
``68f3e0875bdb9ebd86be04e912a58b1259d374f1`` was retrieved for unchanged
Git-based assertions; no fabricated replacement or test-reference edit is used.

The independently required ``tools/all`` target remains unrun. Its 29 immediate
prerequisites include source-local writers, C-selected leaf programs and
selftests that can report success with only partial collections. Native
invocation, per-collection outcomes and actual language ownership are required;
neither a filename census nor aggregate exit zero would close that contract.

Remaining work and priority
---------------------------

Virtio-9p reconstruction and the outstanding native/runtime validation of all
new providers remain separate work. Device-driver translation is deferred until core kernel,
memory, filesystems and networking. Existing driver candidates are preserved;
unchanged C drivers may still supply build dependencies or test fixtures.

Acceptance requires applicable original C-source tests built through their
original recipes to exercise verified Rust providers, with matched C controls
and recorded configuration, ABI, symbols and artifacts. Supplemental checks and
translated test suites do not replace that requirement. Memory-accounting,
strict CFI-symbol and broader configuration/architecture gaps remain open.

Coherent source changes are committed incrementally. The complete migration
and the subsequent Lubuntu/Firefox A/B workflow remain unfinished. Module work
and its bounded validation are tracked in the parent Lupos repository issues.
