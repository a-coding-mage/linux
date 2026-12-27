// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust owner of mm/maccess.c: the single accesses with
 * their exception table entries, instrumentation and the architecture's user
 * access macros. The copy and string logic lives in mm/maccess.rs.
 */
#include <linux/export.h>
#include <linux/instrumented.h>
#include <linux/kmsan-checks.h>
#include <linux/mm.h>
#include <linux/uaccess.h>
#include <asm/tlb.h>

bool lupos_maccess_get_u64(void *dst, const void *src);
bool lupos_maccess_get_u32(void *dst, const void *src);
bool lupos_maccess_get_u16(void *dst, const void *src);
bool lupos_maccess_get_u8(void *dst, const void *src);
bool lupos_maccess_put_u64(void *dst, const void *src);
bool lupos_maccess_put_u32(void *dst, const void *src);
bool lupos_maccess_put_u16(void *dst, const void *src);
bool lupos_maccess_put_u8(void *dst, const void *src);
void lupos_maccess_pagefault_disable(void);
void lupos_maccess_pagefault_enable(void);
void lupos_maccess_check_memory(const void *src, size_t size);
void lupos_maccess_instrument_write(const void *dst, size_t size);
bool lupos_maccess_user_readable(const void __user *src, size_t size);
bool lupos_maccess_nmi_uaccess_okay(void);
bool lupos_maccess_access_ok(const void __user *dst, size_t size);
unsigned long lupos_maccess_copy_from_user(void *dst, const void __user *src,
					   unsigned long n);
unsigned long lupos_maccess_copy_to_user(void __user *dst, const void *src,
					 unsigned long n);
long lupos_maccess_strncpy_from_user(char *dst, const void __user *src,
				     long count);
long lupos_maccess_strnlen_user(const void __user *src, long count);
void lupos_maccess_warn_overflow(int size, unsigned long count);

/* Weak like the original, so that an architecture can replace it. */
bool __weak copy_from_kernel_nofault_allowed(const void *unsafe_src,
		size_t size)
{
	return true;
}

bool lupos_maccess_get_u64(void *dst, const void *src)
{
	__get_kernel_nofault(dst, src, u64, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_get_u32(void *dst, const void *src)
{
	__get_kernel_nofault(dst, src, u32, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_get_u16(void *dst, const void *src)
{
	__get_kernel_nofault(dst, src, u16, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_get_u8(void *dst, const void *src)
{
	__get_kernel_nofault(dst, src, u8, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_put_u64(void *dst, const void *src)
{
	__put_kernel_nofault(dst, src, u64, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_put_u32(void *dst, const void *src)
{
	__put_kernel_nofault(dst, src, u32, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_put_u16(void *dst, const void *src)
{
	__put_kernel_nofault(dst, src, u16, Efault);
	return true;
Efault:
	return false;
}

bool lupos_maccess_put_u8(void *dst, const void *src)
{
	__put_kernel_nofault(dst, src, u8, Efault);
	return true;
Efault:
	return false;
}

void lupos_maccess_pagefault_disable(void)
{
	pagefault_disable();
}

void lupos_maccess_pagefault_enable(void)
{
	pagefault_enable();
}

void lupos_maccess_check_memory(const void *src, size_t size)
{
	kmsan_check_memory(src, size);
}

void lupos_maccess_instrument_write(const void *dst, size_t size)
{
	instrument_write(dst, size);
}

bool lupos_maccess_user_readable(const void __user *src, size_t size)
{
	return __access_ok(src, size);
}

bool lupos_maccess_nmi_uaccess_okay(void)
{
	return nmi_uaccess_okay();
}

bool lupos_maccess_access_ok(const void __user *dst, size_t size)
{
	return access_ok(dst, size);
}

unsigned long lupos_maccess_copy_from_user(void *dst, const void __user *src,
					   unsigned long n)
{
	return __copy_from_user_inatomic(dst, src, n);
}

unsigned long lupos_maccess_copy_to_user(void __user *dst, const void *src,
					 unsigned long n)
{
	return __copy_to_user_inatomic(dst, src, n);
}

long lupos_maccess_strncpy_from_user(char *dst, const void __user *src,
				     long count)
{
	return strncpy_from_user(dst, src, count);
}

long lupos_maccess_strnlen_user(const void __user *src, long count)
{
	return strnlen_user(src, count);
}

void lupos_maccess_warn_overflow(int size, unsigned long count)
{
	WARN(1, "Buffer overflow detected (%d < %lu)!\n", size, count);
}
