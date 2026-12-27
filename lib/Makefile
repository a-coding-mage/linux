# SPDX-License-Identifier: GPL-2.0
#
# Makefile for some libs needed in the kernel.
#

ccflags-remove-$(CONFIG_FUNCTION_TRACER) += $(CC_FLAGS_FTRACE)

# Branch profiling isn't noinstr-safe
ifdef CONFIG_TRACE_BRANCH_PROFILING
CFLAGS_smp_processor_id.o += -DDISABLE_BRANCH_PROFILING
endif

# These files are disabled because they produce lots of non-interesting and/or
# flaky coverage that is not a function of syscall inputs. For example,
# rbtree can be global and individual rotations don't correlate with inputs.
KCOV_INSTRUMENT_string.o := n
KCOV_INSTRUMENT_rbtree.o := n
KCOV_INSTRUMENT_rbtree_rust.o := n
KCOV_INSTRUMENT_list_debug.o := n
KCOV_INSTRUMENT_debugobjects.o := n
KCOV_INSTRUMENT_dynamic_debug.o := n
KCOV_INSTRUMENT_fault-inject.o := n
KCOV_INSTRUMENT_find_bit.o := n
KCOV_INSTRUMENT_find_bit_rust.o := n

# string.o implements standard library functions like memset/memcpy etc.
# Use -ffreestanding to ensure that the compiler does not try to "optimize"
# them into calls to themselves.
CFLAGS_string.o := -ffreestanding
# The Rust provider's native leaf keeps the same flags; string_rust.rs is a
# #![no_builtins] crate for the same reason.
CFLAGS_string_native.o := -ffreestanding
KCOV_INSTRUMENT_string_native.o := n

# Early boot use of cmdline, don't instrument it
ifdef CONFIG_AMD_MEM_ENCRYPT
KASAN_SANITIZE_string.o := n
KASAN_SANITIZE_string_native.o := n

CFLAGS_string.o += -fno-stack-protector
CFLAGS_string_native.o += -fno-stack-protector
endif

ifeq ($(CONFIG_RUST_CTYPE),y)
lib-y := ctype_rust.o
else
lib-y := ctype.o
endif

ifeq ($(CONFIG_RUST_CMDLINE),y)
cmdline-provider := cmdline_rust.o
# The implementation basename changes, but the provider still owns lib/cmdline.
$(obj)/cmdline_rust.o: modfile := lib/cmdline
else
cmdline-provider := cmdline.o
endif

# Retain the original rbtree selection and ownership identity by default.
ifeq ($(CONFIG_RUST_RBTREE),y)
rbtree-provider := rbtree_rust.o
$(obj)/rbtree_rust.o: modfile := lib/rbtree
else
rbtree-provider := rbtree.o
endif

# Keep argv_split at its original archive position and ownership identity.
ifeq ($(CONFIG_RUST_ARGV_SPLIT),y)
argv-split-provider := argv_split_rust.o
$(obj)/argv_split_rust.o: modfile := lib/argv_split
else
argv-split-provider := argv_split.o
endif

# Keep llist's original object slot and translation-unit identity.
ifeq ($(CONFIG_RUST_LLIST),y)
llist-provider := llist_rust.o llist_helpers.o
$(obj)/llist_rust.o: modfile := lib/llist
else
llist-provider := llist.o
endif

# Keep lwq's original object slot and translation-unit identity.
ifeq ($(CONFIG_RUST_LWQ),y)
lwq-provider := lwq_rust.o lwq_helpers.o
$(obj)/lwq_rust.o: modfile := lib/lwq
else
lwq-provider := lwq.o
endif

ifeq ($(CONFIG_RUST_MEMCAT_P),y)
memcat-p-provider := memcat_p_rust.o memcat_p_helpers.o
$(obj)/memcat_p_rust.o: modfile := lib/memcat_p
else
memcat-p-provider := memcat_p.o
endif

ifeq ($(CONFIG_RUST_KLIST),y)
klist-provider := klist_rust.o klist_helpers.o
$(obj)/klist_rust.o: modfile := lib/klist
else
klist-provider := klist.o
endif

ifeq ($(CONFIG_RUST_CPUMASK),y)
cpumask-provider := cpumask_rust.o cpumask_helpers.o
$(obj)/cpumask_rust.o: modfile := lib/cpumask
else
cpumask-provider := cpumask.o
endif

ifeq ($(CONFIG_RUST_DEBUG_LOCKS),y)
debug-locks-provider := debug_locks_rust.o debug_locks_helpers.o
$(obj)/debug_locks_rust.o: modfile := lib/debug_locks
else
debug-locks-provider := debug_locks.o
endif

ifeq ($(CONFIG_RUST_BUST_SPINLOCKS),y)
bust-spinlocks-provider := bust_spinlocks_rust.o
$(obj)/bust_spinlocks_rust.o: modfile := lib/bust_spinlocks
else
bust-spinlocks-provider := bust_spinlocks.o
endif

ifeq ($(CONFIG_RUST_IS_SINGLE_THREADED),y)
is-single-threaded-provider := is_single_threaded_rust.o
$(obj)/is_single_threaded_rust.o: modfile := lib/is_single_threaded
else
is-single-threaded-provider := is_single_threaded.o
endif

ifeq ($(CONFIG_RUST_NET_UTILS),y)
net-utils-provider := net_utils_rust.o net_utils_helpers.o
$(obj)/net_utils_rust.o: modfile := lib/net_utils
else
net-utils-provider := net_utils.o
endif

ifeq ($(CONFIG_RUST_CHECK_SIGNATURE),y)
check-signature-provider := check_signature_rust.o
$(obj)/check_signature_rust.o: modfile := lib/check_signature
else
check-signature-provider := check_signature.o
endif

ifeq ($(CONFIG_RUST_KSTRTOX),y)
kstrtox-provider := kstrtox_rust.o kstrtox_helpers.o
$(obj)/kstrtox_rust.o: modfile := lib/kstrtox
else
kstrtox-provider := kstrtox.o
endif

ifeq ($(CONFIG_RUST_SEQ_BUF),y)
seq-buf-provider := seq_buf_rust.o seq_buf_helpers.o
$(obj)/seq_buf_rust.o: modfile := lib/seq_buf
RUST_ALLOWED_FEATURES_seq_buf_rust.o += c_variadic
else
seq-buf-provider := seq_buf.o
endif

ifeq ($(CONFIG_RUST_STRING_HELPERS),y)
string-helpers-provider := string_helpers_rust.o string_helpers_helpers.o
$(obj)/string_helpers_rust.o: modfile := lib/string_helpers
else
string-helpers-provider := string_helpers.o
endif

ifeq ($(CONFIG_RUST_STRING),y)
string-provider := string_rust.o string_native.o
$(obj)/string_rust.o: modfile := lib/string
else
string-provider := string.o
endif

ifeq ($(CONFIG_RUST_FIND_BIT),y)
find-bit-provider := find_bit_rust.o
$(obj)/find_bit_rust.o: modfile := lib/find_bit
else
find-bit-provider := find_bit.o
endif

ifeq ($(CONFIG_RUST_BITMAP),y)
bitmap-provider := bitmap_rust.o bitmap_helpers.o
$(obj)/bitmap_rust.o: modfile := lib/bitmap
else
bitmap-provider := bitmap.o
endif

ifeq ($(CONFIG_RUST_BITMAP_STR),y)
bitmap-str-provider := bitmap_str_rust.o
$(obj)/bitmap_str_rust.o: modfile := lib/bitmap-str
else
bitmap-str-provider := bitmap-str.o
endif

ifeq ($(CONFIG_RUST_TIMERQUEUE),y)
timerqueue-provider := timerqueue_rust.o timerqueue_helpers.o
$(obj)/timerqueue_rust.o: modfile := lib/timerqueue
else
timerqueue-provider := timerqueue.o
endif

ifeq ($(CONFIG_RUST_ERRSEQ),y)
errseq-provider := errseq_rust.o errseq_helpers.o
$(obj)/errseq_rust.o: modfile := lib/errseq
else
errseq-provider := errseq.o
endif

ifeq ($(CONFIG_RUST_DEC_AND_LOCK),y)
dec-and-lock-provider := dec_and_lock_rust.o dec_and_lock_helpers.o
$(obj)/dec_and_lock_rust.o: modfile := lib/dec_and_lock
else
dec-and-lock-provider := dec_and_lock.o
endif

ifeq ($(CONFIG_RUST_KASPRINTF),y)
kasprintf-provider := kasprintf_rust.o kasprintf_helpers.o
$(obj)/kasprintf_rust.o: modfile := lib/kasprintf
RUST_ALLOWED_FEATURES_kasprintf_rust.o += c_variadic,link_llvm_intrinsics
else
kasprintf-provider := kasprintf.o
endif

ifeq ($(CONFIG_RUST_REFCOUNT),y)
refcount-provider := refcount_rust.o refcount_helpers.o
$(obj)/refcount_rust.o: modfile := lib/refcount
else
refcount-provider := refcount.o
endif

ifeq ($(CONFIG_RUST_LOCKREF),y)
lockref-provider := lockref_rust.o lockref_helpers.o
$(obj)/lockref_rust.o: modfile := lib/lockref
else
lockref-provider := lockref.o
endif

ifeq ($(CONFIG_RUST_RCUREF),y)
rcuref-provider := rcuref_rust.o rcuref_helpers.o
$(obj)/rcuref_rust.o: modfile := lib/rcuref
else
rcuref-provider := rcuref.o
endif

ifeq ($(CONFIG_RUST_ONCE),y)
once-provider := once_rust.o once_helpers.o
$(obj)/once_rust.o: modfile := lib/once
else
once-provider := once.o
endif

ifeq ($(CONFIG_RUST_EXTABLE),y)
extable-provider := extable_rust.o extable_helpers.o
$(obj)/extable_rust.o: modfile := lib/extable
else
extable-provider := extable.o
endif

# Keep random32's original object slot and translation-unit identity.
ifeq ($(CONFIG_RUST_RANDOM32),y)
random32-provider := random32_rust.o random32_helpers.o
$(obj)/random32_rust.o: modfile := lib/random32
else
random32-provider := random32.o
endif

# Keep ratelimit's original archive slot and translation-unit identity.
ifeq ($(CONFIG_RUST_RATELIMIT),y)
ratelimit-provider := ratelimit_rust.o ratelimit_helpers.o
$(obj)/ratelimit_rust.o: modfile := lib/ratelimit
else
ratelimit-provider := ratelimit.o
endif

# Keep siphash's original archive slot and translation-unit identity.
ifeq ($(CONFIG_RUST_SIPHASH),y)
siphash-provider := siphash_rust.o siphash_helpers.o
$(obj)/siphash_rust.o: modfile := lib/siphash
else
siphash-provider := siphash.o
endif

# Preserve the early parser's original archive slot and built-in identity.
ifeq ($(CONFIG_RUST_EARLYCPIO),y)
earlycpio-provider := earlycpio_rust.o
$(obj)/earlycpio_rust.o: modfile := lib/earlycpio
else
earlycpio-provider := earlycpio.o
endif

ifeq ($(CONFIG_RUST_PLIST),y)
plist-provider := plist_rust.o $(if $(CONFIG_DEBUG_PLIST),plist_helpers.o)
$(obj)/plist_rust.o $(obj)/plist_helpers.o: private __modname := plist
else
plist-provider := plist.o
endif

# Keep the providers at their original positions in lib.a.
lib-y += $(string-provider) vsprintf.o $(cmdline-provider) \
	 $(rbtree-provider) \
	 $(if $(CONFIG_RUST_RADIX_TREE),radix_tree_rust.o radix_tree_helpers.o,radix-tree.o) \
	 $(timerqueue-provider) \
	 $(if $(CONFIG_RUST_XARRAY),xarray_rust.o xarray_helpers.o,xarray.o) \
	 maple_tree.o $(if $(CONFIG_RUST_IDR),idr_rust.o idr_helpers.o,idr.o) $(extable-provider) irq_regs.o $(argv-split-provider) \
	 $(if $(CONFIG_RUST_FLEX_PROPORTIONS),flex_proportions_rust.o flex_proportions_helpers.o,flex_proportions.o) \
	 $(ratelimit-provider) \
	 $(is-single-threaded-provider) $(plist-provider) decompress.o kobject_uevent.o \
	 $(earlycpio-provider) $(seq-buf-provider) $(siphash-provider) $(dec-and-lock-provider) \
	 nmi_backtrace.o
ifeq ($(CONFIG_RUST_WIN_MINMAX),y)
lib-y += win_minmax_rust.o
else
lib-y += win_minmax.o
endif
lib-y += $(memcat-p-provider) \
	 buildid.o $(if $(CONFIG_RUST_OBJPOOL),objpool_rust.o objpool_helpers.o,objpool.o) \
	 iomem_copy.o $(if $(CONFIG_RUST_SYS_INFO),sys_info_rust.o sys_info_helpers.o,sys_info.o)

ifeq ($(CONFIG_RUST_UNION_FIND),y)
lib-$(CONFIG_UNION_FIND) += union_find_rust.o
$(obj)/union_find_rust.o: modfile := lib/union_find
else
lib-$(CONFIG_UNION_FIND) += union_find.o
endif
ifeq ($(CONFIG_RUST_DUMP_STACK),y)
lib-$(CONFIG_PRINTK) += dump_stack_rust.o dump_stack_helpers.o
$(obj)/dump_stack_rust.o: modfile := lib/dump_stack
RUST_ALLOWED_FEATURES_dump_stack_rust.o += c_variadic
else
lib-$(CONFIG_PRINTK) += dump_stack.o
endif
lib-$(CONFIG_SMP) += $(cpumask-provider)
lib-$(CONFIG_MIN_HEAP) += min_heap.o

lib-y	+= $(if $(CONFIG_RUST_KOBJECT),kobject_rust.o kobject_helpers.o,kobject.o) $(klist-provider)
obj-y	+= $(lockref-provider)

CONTEXT_ANALYSIS_rhashtable.o := y

ifeq ($(CONFIG_RUST_BCD),y)
obj-y += bcd_rust.o
else
obj-y += bcd.o
endif

ifeq ($(CONFIG_RUST_SORT),y)
obj-y += sort_rust.o
$(obj)/sort_rust.o: modfile := lib/sort
RUSTFLAGS_sort_rust.o += --extern bindings
else
obj-y += sort.o
endif
ifeq ($(CONFIG_RUST_PARSER),y)
obj-y += parser_rust.o
$(obj)/parser_rust.o: private __modname := parser
else
obj-y += parser.o
endif
ifeq ($(CONFIG_RUST_SCATTERLIST),y)
scatterlist-provider := scatterlist_rust.o scatterlist_helpers.o
RUSTFLAGS_scatterlist_rust.o += --extern bindings
$(obj)/scatterlist_rust.o: modfile := lib/scatterlist
else
scatterlist-provider := scatterlist.o
endif
obj-y += $(debug-locks-provider) $(random32-provider) \
	 $(bust-spinlocks-provider) $(kasprintf-provider) $(bitmap-provider) $(scatterlist-provider)
ifeq ($(CONFIG_RUST_LIST_SORT),y)
obj-y += list_sort_rust.o
else
obj-y += list_sort.o
endif
ifeq ($(CONFIG_RUST_UUID),y)
obj-y += uuid_rust.o
else
obj-y += uuid.o
endif
obj-y += iov_iter.o clz_ctz.o
ifeq ($(CONFIG_RUST_BSEARCH),y)
obj-y += bsearch_rust.o
$(obj)/bsearch_rust.o: modfile := lib/bsearch
RUSTFLAGS_bsearch_rust.o += --extern bindings
else
obj-y += bsearch.o
endif
obj-y += $(find-bit-provider) $(llist-provider) $(lwq-provider)
ifeq ($(CONFIG_RUST_MEMWEIGHT),y)
obj-y += memweight_rust.o
else
obj-y += memweight.o
endif
obj-y += $(if $(CONFIG_RUST_KFIFO),kfifo_rust.o kfifo_helpers.o,kfifo.o) \
	 $(if $(CONFIG_RUST_PERCPU_REFCOUNT),percpu_refcount_rust.o percpu_refcount_helpers.o,percpu-refcount.o) \
	 rhashtable.o
ifeq ($(CONFIG_RUST_BASE64),y)
obj-y += base64_rust.o
RUST_ALLOWED_FEATURES_base64_rust.o := $(if $(CONFIG_PPC),asm_experimental_arch)
else
obj-y += base64.o
endif
obj-y += $(once-provider) $(refcount-provider) $(rcuref-provider) usercopy.o $(errseq-provider) \
	 $(if $(CONFIG_RUST_BUCKET_LOCKS),bucket_locks_rust.o bucket_locks_helpers.o,bucket_locks.o) \
	 $(if $(CONFIG_RUST_GENRADIX),generic_radix_tree_rust.o generic_radix_tree_helpers.o,generic-radix-tree.o) \
	 $(bitmap-str-provider)
$(obj)/kfifo_rust.o $(obj)/kfifo_helpers.o: private __modname := kfifo
$(obj)/generic_radix_tree_rust.o $(obj)/generic_radix_tree_helpers.o: private __modname := generic-radix-tree
obj-y += $(string-helpers-provider)
ifeq ($(CONFIG_RUST_HEXDUMP),y)
obj-y += hexdump_rust.o
else
obj-y += hexdump.o
endif
obj-$(CONFIG_TEST_HEXDUMP) += test_hexdump.o
obj-y += $(kstrtox-provider)
obj-$(CONFIG_FIND_BIT_BENCHMARK) += find_bit_benchmark.o
obj-$(CONFIG_REGION_ALLOC_BENCHMARK) += region_alloc_benchmark.o
obj-$(CONFIG_FIND_BIT_BENCHMARK_RUST) += find_bit_benchmark_rust.o
obj-$(CONFIG_TEST_BPF) += test_bpf.o
test_dhry-objs := dhry_1.o dhry_2.o dhry_run.o
obj-$(CONFIG_TEST_DHRY) += test_dhry.o
obj-$(CONFIG_TEST_FIRMWARE) += test_firmware.o
obj-$(CONFIG_TEST_BITOPS) += test_bitops.o
CFLAGS_test_bitops.o += -Werror
obj-$(CONFIG_TEST_SYSCTL) += test_sysctl.o
obj-$(CONFIG_TEST_IDA) += test_ida.o
obj-$(CONFIG_TEST_UBSAN) += test_ubsan.o
CFLAGS_test_ubsan.o += $(call cc-disable-warning, unused-but-set-variable)
UBSAN_SANITIZE_test_ubsan.o := y
obj-$(CONFIG_TEST_KSTRTOX) += test-kstrtox.o
obj-$(CONFIG_TEST_LKM) += test_module.o
obj-$(CONFIG_TEST_VMALLOC) += test_vmalloc.o
obj-$(CONFIG_TEST_WORKQUEUE) += test_workqueue.o
obj-$(CONFIG_TEST_RHASHTABLE) += test_rhashtable.o
obj-$(CONFIG_TEST_STATIC_KEYS) += test_static_keys.o
obj-$(CONFIG_TEST_STATIC_KEYS) += test_static_key_base.o
obj-$(CONFIG_TEST_DYNAMIC_DEBUG) += test_dynamic_debug.o

obj-$(CONFIG_TEST_BITMAP) += test_bitmap.o
ifeq ($(CONFIG_CC_IS_CLANG)$(CONFIG_KASAN),yy)
# FIXME: Clang breaks test_bitmap_const_eval when KASAN and GCOV are enabled
GCOV_PROFILE_test_bitmap.o := n
endif

obj-$(CONFIG_TEST_XARRAY) += test_xarray.o
obj-$(CONFIG_TEST_MAPLE_TREE) += test_maple_tree.o
obj-$(CONFIG_TEST_PARMAN) += test_parman.o
obj-$(CONFIG_TEST_KMOD) += test_kmod.o
obj-$(CONFIG_TEST_DEBUG_VIRTUAL) += test_debug_virtual.o
obj-$(CONFIG_TEST_MEMCAT_P) += test_memcat_p.o
obj-$(CONFIG_TEST_OBJAGG) += test_objagg.o
obj-$(CONFIG_TEST_MEMINIT) += test_meminit.o
obj-$(CONFIG_TEST_LOCKUP) += test_lockup.o
obj-$(CONFIG_TEST_HMM) += test_hmm.o
obj-$(CONFIG_TEST_FREE_PAGES) += test_free_pages.o
obj-$(CONFIG_TEST_REF_TRACKER) += test_ref_tracker.o
obj-$(CONFIG_TEST_OBJPOOL) += test_objpool.o
obj-$(CONFIG_TEST_KEXEC_HANDOVER) += test_kho.o

obj-$(CONFIG_TEST_FPU) += test_fpu.o
test_fpu-y := test_fpu_glue.o test_fpu_impl.o
CFLAGS_test_fpu_impl.o += $(CC_FLAGS_FPU)
CFLAGS_REMOVE_test_fpu_impl.o += $(CC_FLAGS_NO_FPU)

obj-y += kunit/

ifeq ($(CONFIG_DEBUG_KOBJECT),y)
CFLAGS_kobject.o += -DDEBUG
CFLAGS_kobject_helpers.o += -DDEBUG
CFLAGS_kobject_uevent.o += -DDEBUG
endif

obj-$(CONFIG_DEBUG_INFO_REDUCED) += debug_info.o
CFLAGS_debug_info.o += $(call cc-option, -femit-struct-debug-detailed=any)

obj-y += math/ crc/ crypto/ tests/ vdso/ raid/

obj-$(CONFIG_GENERIC_IOMAP) += iomap.o
obj-$(CONFIG_HAS_IOMEM) += $(if $(CONFIG_RUST_IOMAP_COPY),iomap_copy_rust.o,iomap_copy.o) $(if $(CONFIG_RUST_DEVRES_IOMAP),devres_rust.o devres_helpers.o,devres.o)
obj-$(CONFIG_CHECK_SIGNATURE) += $(check-signature-provider)
obj-$(CONFIG_DEBUG_LOCKING_API_SELFTESTS) += locking-selftest.o

obj-$(CONFIG_GENERIC_CPU_CACHE_MAINTENANCE) += cache_maint.o

lib-y += $(if $(CONFIG_RUST_LOGIC_PIO),logic_pio_rust.o logic_pio_helpers.o,logic_pio.o)

lib-$(CONFIG_INDIRECT_IOMEM) += logic_iomem.o

obj-$(CONFIG_TRACE_MMIO_ACCESS) += trace_readwrite.o

ifeq ($(CONFIG_RUST_HWEIGHT),y)
obj-$(CONFIG_GENERIC_HWEIGHT) += hweight_rust.o
else
obj-$(CONFIG_GENERIC_HWEIGHT) += hweight.o
endif

obj-$(CONFIG_BTREE) += btree.o
obj-$(CONFIG_INTERVAL_TREE) += $(if $(CONFIG_RUST_INTERVAL_TREE),interval_tree_rust.o,interval_tree.o)
$(obj)/interval_tree_rust.o: private __modname := interval_tree
obj-$(CONFIG_ASSOCIATIVE_ARRAY) += assoc_array.o
obj-$(CONFIG_DEBUG_PREEMPT) += smp_processor_id.o
obj-$(CONFIG_LIST_HARDENED) += list_debug.o
obj-$(CONFIG_DEBUG_OBJECTS) += debugobjects.o

obj-$(CONFIG_GENERIC_BITREVERSE) += bitrev.o
ifeq ($(CONFIG_RUST_BITREV),y)
bitrev-y := bitrev_rust.o
endif
obj-$(CONFIG_LINEAR_RANGES) += linear_ranges.o
obj-$(CONFIG_PACKING)	+= packing.o
obj-$(CONFIG_PACKING_KUNIT_TEST) += packing_test.o
obj-$(CONFIG_XXHASH) += $(if $(CONFIG_RUST_XXHASH),xxhash_rust.o,xxhash.o)
$(obj)/xxhash_rust.o: private __modname := xxhash
obj-$(CONFIG_GENERIC_ALLOCATOR) += $(if $(CONFIG_RUST_GENERIC_ALLOCATOR),genalloc_rust.o genalloc_helpers.o,genalloc.o)

obj-$(CONFIG_842_COMPRESS) += 842/
obj-$(CONFIG_842_DECOMPRESS) += 842/
obj-$(CONFIG_ZLIB_INFLATE) += zlib_inflate/
obj-$(CONFIG_ZLIB_DEFLATE) += zlib_deflate/
obj-$(CONFIG_ZLIB_DFLTCC) += zlib_dfltcc/
obj-$(CONFIG_REED_SOLOMON) += reed_solomon/
obj-$(CONFIG_BCH) += bch.o
obj-$(CONFIG_LZO_COMPRESS) += lzo/
obj-$(CONFIG_LZO_DECOMPRESS) += lzo/
obj-$(CONFIG_LZ4_COMPRESS) += lz4/
obj-$(CONFIG_LZ4HC_COMPRESS) += lz4/
obj-$(CONFIG_LZ4_DECOMPRESS) += lz4/
obj-$(CONFIG_ZSTD_COMPRESS) += zstd/
obj-$(CONFIG_ZSTD_DECOMPRESS) += zstd/
obj-$(CONFIG_XZ_DEC) += xz/

ifeq ($(CONFIG_RUST_DECOMPRESS_GZIP),y)
ifneq ($(CONFIG_DECOMPRESS_GZIP),y)
$(error RUST_DECOMPRESS_GZIP requires the built-in DECOMPRESS_GZIP row)
endif
ifneq ($(CONFIG_RUST_ZLIB_INFLATE),y)
$(error RUST_DECOMPRESS_GZIP requires the Rust zlib inflate provider)
endif
lib-y += decompress_inflate_rust.o
$(obj)/decompress_inflate_rust.o: modfile := lib/decompress_inflate
$(obj)/decompress_inflate_rust.o: $(objtree)/rust/bindings/zlib_inflate_generated.rs
else
lib-$(CONFIG_DECOMPRESS_GZIP) += decompress_inflate.o
endif
lib-$(CONFIG_DECOMPRESS_BZIP2) += decompress_bunzip2.o
lib-$(CONFIG_DECOMPRESS_LZMA) += decompress_unlzma.o
lib-$(CONFIG_DECOMPRESS_XZ) += decompress_unxz.o
lib-$(CONFIG_DECOMPRESS_LZO) += decompress_unlzo.o
lib-$(CONFIG_DECOMPRESS_LZ4) += decompress_unlz4.o
lib-$(CONFIG_DECOMPRESS_ZSTD) += decompress_unzstd.o

obj-$(CONFIG_TEXTSEARCH) += textsearch.o
obj-$(CONFIG_TEXTSEARCH_KMP) += ts_kmp.o
obj-$(CONFIG_TEXTSEARCH_BM) += ts_bm.o
obj-$(CONFIG_TEXTSEARCH_FSM) += ts_fsm.o
obj-$(CONFIG_SMP) += $(if $(CONFIG_RUST_PERCPU_COUNTER),percpu_counter_rust.o percpu_counter_helpers.o,percpu_counter.o)
obj-$(CONFIG_AUDIT_GENERIC) += audit.o
obj-$(CONFIG_AUDIT_COMPAT_GENERIC) += compat_audit.o

obj-$(CONFIG_IOMMU_HELPER) += iommu-helper.o
obj-$(CONFIG_FAULT_INJECTION) += fault-inject.o
obj-$(CONFIG_FAULT_INJECTION_USERCOPY) += fault-inject-usercopy.o
obj-$(CONFIG_NOTIFIER_ERROR_INJECTION) += notifier-error-inject.o
obj-$(CONFIG_PM_NOTIFIER_ERROR_INJECT) += pm-notifier-error-inject.o
obj-$(CONFIG_NETDEV_NOTIFIER_ERROR_INJECT) += netdev-notifier-error-inject.o
obj-$(CONFIG_MEMORY_NOTIFIER_ERROR_INJECT) += memory-notifier-error-inject.o
obj-$(CONFIG_OF_RECONFIG_NOTIFIER_ERROR_INJECT) += \
	of-reconfig-notifier-error-inject.o
obj-$(CONFIG_FUNCTION_ERROR_INJECTION) += error-inject.o

obj-$(CONFIG_CODE_TAGGING) += codetag.o

ifeq ($(CONFIG_RUST_BUG),y)
lib-$(CONFIG_GENERIC_BUG) += bug_rust.o bug_helpers.o
$(obj)/bug_rust.o: modfile := lib/bug
else
lib-$(CONFIG_GENERIC_BUG) += bug.o
endif

obj-$(CONFIG_HAVE_ARCH_TRACEHOOK) += syscall.o
obj-$(CONFIG_ARCH_NEED_CMPXCHG_1_EMU) += cmpxchg-emu.o

obj-$(CONFIG_DYNAMIC_DEBUG_CORE) += dynamic_debug.o
#ensure exported functions have prototypes
CFLAGS_dynamic_debug.o := -DDYNAMIC_DEBUG_MODULE

ifeq ($(CONFIG_RUST_ERRNAME),y)
obj-$(CONFIG_SYMBOLIC_ERRNAME) += errname_rust.o
$(obj)/errname_rust.o: modfile := lib/errname
else
obj-$(CONFIG_SYMBOLIC_ERRNAME) += errname.o
endif

obj-$(CONFIG_NLATTR) += $(if $(CONFIG_RUST_NLATTR),nlattr_rust.o nlattr_helpers.o,nlattr.o)

obj-$(CONFIG_LRU_CACHE) += lru_cache.o

obj-$(CONFIG_GENERIC_CSUM) += checksum.o

obj-$(CONFIG_GENERIC_ATOMIC64) += atomic64.o

obj-$(CONFIG_ATOMIC64_SELFTEST) += atomic64_test.o

obj-$(CONFIG_CPU_RMAP) += $(if $(CONFIG_RUST_CPU_RMAP),cpu_rmap_rust.o cpu_rmap_helpers.o,cpu_rmap.o)

obj-$(CONFIG_CLOSURES) += closure.o

obj-$(CONFIG_DQL) += $(if $(CONFIG_RUST_DQL),dynamic_queue_limits_rust.o dynamic_queue_limits_helpers.o,dynamic_queue_limits.o)
$(obj)/dynamic_queue_limits_rust.o $(obj)/dynamic_queue_limits_helpers.o: private __modname := dynamic_queue_limits

obj-$(CONFIG_GLOB) += glob.o
ifeq ($(CONFIG_RUST_GLOB),y)
# Keep glob.o in the original archive slot and retain its build identity.
$(obj)/glob.o: $(src)/glob_rust.rs FORCE
	+$(call if_changed_rule,rustc_o_rs)

# Explicit targets have no implicit stem; keep the canonical owner identity.
$(addprefix $(obj)/,glob.o glob.s glob.ll glob.rsi .rust-listing/glob.o): private modname-multi = \
    $(sort $(foreach m,$(multi-obj-ym),\
        $(if $(filter $(target-stem).o,$(call suffix-search,$m,.o,-objs -y -m)),$(m:.o=))))

# Inspection uses the selected source and its canonical per-object policy.
$(addprefix $(obj)/,glob.s glob.ll glob.rsi): private target-stem := glob
$(addprefix $(obj)/,glob.s glob.ll glob.rsi): private part-of-builtin = $(if $(filter $(obj)/glob.o,$(real-obj-y) $(lib-y)),y)
$(addprefix $(obj)/,glob.s glob.ll glob.rsi): private part-of-module = $(if $(filter $(obj)/glob.o,$(real-obj-m)),y)
$(obj)/glob.s: $(src)/glob_rust.rs $(src)/glob.rs FORCE
	+$(call if_changed_dep,rustc_s_rs)
$(obj)/glob.ll: $(src)/glob_rust.rs $(src)/glob.rs FORCE
	+$(call if_changed_dep,rustc_ll_rs)
$(obj)/glob.rsi: $(src)/glob_rust.rs $(src)/glob.rs FORCE
	+$(call if_changed_dep,rustc_rsi_rs)

# Debug information belongs only to this unlinked listing object.
$(obj)/.rust-listing/glob.o: private target-stem := glob
$(obj)/.rust-listing/glob.o: private part-of-builtin = $(if $(filter $(obj)/glob.o,$(real-obj-y) $(lib-y)),y)
$(obj)/.rust-listing/glob.o: private part-of-module = $(if $(filter $(obj)/glob.o,$(real-obj-m)),y)
$(obj)/.rust-listing/glob.o: private is-single-obj-m = $(and $(part-of-module),$(filter $(obj)/glob.o,$(obj-m)),y)
$(obj)/.rust-listing/glob.o: private override RUSTFLAGS_KERNEL += -Cdebuginfo=2
$(obj)/.rust-listing/glob.o: private override RUSTFLAGS_MODULE += -Cdebuginfo=2
$(obj)/.rust-listing/glob.o: private override KBUILD_CFLAGS += -g
$(obj)/.rust-listing/glob.o: $(src)/glob_rust.rs $(src)/glob.rs FORCE
	+$(call if_changed_rule,rustc_o_rs)
quiet_cmd_glob_rust_lst_elf = LD      $@
      cmd_glob_rust_lst_elf = $(LD) $(ld_flags) -r -o $@ $<
$(obj)/.rust-listing-elf/glob.o: $(obj)/.rust-listing/glob.o FORCE
	$(call if_changed,glob_rust_lst_elf)
# Keep makelst's real System.map behavior, including creation and deletion.
quiet_cmd_glob_rust_lst = MKLST   $@
      cmd_glob_rust_lst = : System.map=$(if $(wildcard System.map),present,absent); \
	$(CONFIG_SHELL) $(srctree)/scripts/makelst $< System.map $(OBJDUMP) > $@
$(obj)/glob.lst: $(obj)/.rust-listing-elf/glob.o $(srctree)/scripts/makelst \
	$(wildcard System.map) FORCE
	$(call if_changed,glob_rust_lst)
targets += glob.s glob.ll glob.rsi glob.lst \
	.rust-listing/glob.o .rust-listing-elf/glob.o
endif

obj-$(CONFIG_DIMLIB) += dim/
obj-$(CONFIG_SIGNATURE) += digsig.o

lib-$(CONFIG_CLZ_TAB) += $(if $(CONFIG_RUST_CLZ_TAB),clz_tab_rust.o,clz_tab.o)
$(obj)/clz_tab_rust.o: private __modname := clz_tab

obj-$(CONFIG_GENERIC_STRNCPY_FROM_USER) += strncpy_from_user.o
obj-$(CONFIG_GENERIC_STRNLEN_USER) += strnlen_user.o

obj-$(CONFIG_GENERIC_NET_UTILS) += $(net-utils-provider)

obj-$(CONFIG_SG_SPLIT) += sg_split.o
obj-$(CONFIG_SG_POOL) += $(if $(CONFIG_RUST_SG_POOL),sg_pool_rust.o sg_pool_helpers.o,sg_pool.o)
obj-$(CONFIG_MEMREGION) += memregion.o
obj-$(CONFIG_STMP_DEVICE) += stmp_device.o
obj-$(CONFIG_IRQ_POLL) += irq_poll.o

# stackdepot.c should not be instrumented or call instrumented functions.
# Prevent the compiler from calling builtins like memcmp() or bcmp() from this
# file.
CFLAGS_stackdepot.o += -fno-builtin
CONTEXT_ANALYSIS_stackdepot.o := y
obj-$(CONFIG_STACKDEPOT) += stackdepot.o
KASAN_SANITIZE_stackdepot.o := n
# In particular, instrumenting stackdepot.c with KMSAN will result in infinite
# recursion.
KMSAN_SANITIZE_stackdepot.o := n
KCOV_INSTRUMENT_stackdepot.o := n

obj-$(CONFIG_REF_TRACKER) += ref_tracker.o

libfdt_files = fdt.o fdt_ro.o fdt_wip.o fdt_rw.o fdt_sw.o fdt_strerror.o \
	       fdt_empty_tree.o fdt_addresses.o
$(foreach file, $(libfdt_files), \
	$(eval CFLAGS_$(file) = -I $(srctree)/scripts/dtc/libfdt))
lib-$(CONFIG_LIBFDT) += $(libfdt_files)

obj-$(CONFIG_BOOT_CONFIG) += bootconfig.o
obj-$(CONFIG_BOOT_CONFIG_EMBED) += bootconfig-data.o

$(obj)/bootconfig-data.o: $(obj)/default.bconf

targets += default.bconf
filechk_defbconf = cat $(or $(real-prereqs), /dev/null)
$(obj)/default.bconf: $(CONFIG_BOOT_CONFIG_EMBED_FILE) FORCE
	$(call filechk,defbconf)

obj-$(CONFIG_CMDLINE_FROM_BOOTCONFIG) += embedded-cmdline.o
$(obj)/embedded-cmdline.o: $(obj)/embedded_cmdline.bin

# Render the bootconfig "kernel" subtree to a flat cmdline string using
# the userspace tools/bootconfig parser (-C mode). The runtime prepend
# helper enforces COMMAND_LINE_SIZE at boot, so no build-time size
# check is performed here (COMMAND_LINE_SIZE is an arch header
# constant, not a Kconfig value).
quiet_cmd_render_cmdline = BCONF2C $@
      cmd_render_cmdline = \
	$(objtree)/tools/bootconfig/bootconfig -C $< > $@

targets += embedded_cmdline.bin
$(obj)/embedded_cmdline.bin: $(obj)/default.bconf $(objtree)/tools/bootconfig/bootconfig FORCE
	$(call if_changed,render_cmdline)

obj-$(CONFIG_RBTREE_TEST) += rbtree_test.o
obj-$(CONFIG_INTERVAL_TREE_TEST) += interval_tree_test.o

obj-$(CONFIG_PERCPU_TEST) += percpu_test.o

obj-$(CONFIG_ASN1) += $(if $(CONFIG_RUST_ASN1),asn1_decoder_rust.o asn1_decoder_helpers.o,asn1_decoder.o)
$(obj)/asn1_decoder_rust.o $(obj)/asn1_decoder_helpers.o: private __modname := asn1_decoder
obj-$(CONFIG_ASN1_ENCODER) += asn1_encoder.o

obj-$(CONFIG_FONT_SUPPORT) += fonts/

#
# Build a fast OID lookip registry from include/linux/oid_registry.h
#
obj-$(CONFIG_OID_REGISTRY) += $(if $(CONFIG_RUST_OID_REGISTRY),oid_registry_rust.o oid_registry_helpers.o,oid_registry.o)
$(obj)/oid_registry_rust.o $(obj)/oid_registry_helpers.o: private __modname := oid_registry

$(obj)/oid_registry.o $(obj)/oid_registry_helpers.o: $(obj)/oid_registry_data.c

$(obj)/oid_registry_data.c: $(srctree)/include/linux/oid_registry.h \
			    $(src)/build_OID_registry
	$(call cmd,build_OID_registry)

quiet_cmd_build_OID_registry = GEN     $@
      cmd_build_OID_registry = perl $(src)/build_OID_registry $< $@

clean-files	+= oid_registry_data.c

obj-$(CONFIG_UCS2_STRING) += $(if $(CONFIG_RUST_UCS2_STRING),ucs2_string_rust.o,ucs2_string.o)
$(obj)/ucs2_string_rust.o: private __modname := ucs2_string
obj-$(CONFIG_UBSAN) += ubsan.o

UBSAN_SANITIZE_ubsan.o := n
KASAN_SANITIZE_ubsan.o := n
KCSAN_SANITIZE_ubsan.o := n
KMSAN_SANITIZE_ubsan.o := n
CFLAGS_ubsan.o := -fno-stack-protector $(DISABLE_KSTACK_ERASE)

obj-$(CONFIG_SBITMAP) += $(if $(CONFIG_RUST_SBITMAP),sbitmap_rust.o sbitmap_helpers.o,sbitmap.o)

obj-$(CONFIG_PARMAN) += parman.o

obj-y += $(if $(CONFIG_RUST_GROUP_CPUS),group_cpus_rust.o group_cpus_helpers.o,group_cpus.o)

# GCC library routines
obj-$(CONFIG_GENERIC_LIB_ASHLDI3) += ashldi3.o
obj-$(CONFIG_GENERIC_LIB_ASHRDI3) += ashrdi3.o
obj-$(CONFIG_GENERIC_LIB_LSHRDI3) += lshrdi3.o
obj-$(CONFIG_GENERIC_LIB_MULDI3) += muldi3.o
obj-$(CONFIG_GENERIC_LIB_CMPDI2) += cmpdi2.o
obj-$(CONFIG_GENERIC_LIB_UCMPDI2) += ucmpdi2.o
obj-$(CONFIG_OBJAGG) += objagg.o

# pldmfw library
obj-$(CONFIG_PLDMFW) += pldmfw/

obj-$(CONFIG_GENERIC_LIB_DEVMEM_IS_ALLOWED) += devmem_is_allowed.o

obj-$(CONFIG_FIRMWARE_TABLE) += $(if $(CONFIG_RUST_FW_TABLE),fw_table_rust.o fw_table_helpers.o,fw_table.o)

CONTEXT_ANALYSIS_test_context-analysis.o := y
obj-$(CONFIG_CONTEXT_ANALYSIS_TEST) += test_context-analysis.o

subdir-$(CONFIG_FORTIFY_SOURCE) += test_fortify

# Private inspection sidecars remain cleanable after deselection.
clean-files += .rust-listing/ .rust-listing-elf/
