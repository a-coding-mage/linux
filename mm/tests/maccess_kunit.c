// SPDX-License-Identifier: GPL-2.0-only
/*
 * KUnit tests for mm/maccess.c: copies that end at, cross and start in an
 * unmapped page must stop there and report -EFAULT instead of faulting.
 */
#include <kunit/test.h>
#include <linux/mman.h>
#include <linux/uaccess.h>
#include <linux/vmalloc.h>

KUNIT_DEFINE_ACTION_WRAPPER(vfree_action, vfree, const void *);

static char *kernel_page(struct kunit *test)
{
	/* vmalloc() leaves an unmapped guard page behind the area. */
	char *p = vmalloc(PAGE_SIZE);

	KUNIT_ASSERT_NOT_NULL(test, p);
	KUNIT_ASSERT_EQ(test, 0, kunit_add_action_or_reset(test, vfree_action, p));
	for (int i = 0; i < PAGE_SIZE; i++)
		p[i] = i * 7 + 1;
	return p;
}

static void from_kernel(struct kunit *test)
{
	char *end = kernel_page(test) + PAGE_SIZE;
	char buf[40];

	/* Every length and alignment, up to the last mapped byte. */
	for (int len = 0; len <= 32; len++) {
		for (int off = 0; off < 8; off++) {
			memset(buf, 0x5a, sizeof(buf));
			KUNIT_ASSERT_EQ(test, 0, copy_from_kernel_nofault(buf, end - len - off, len));
			KUNIT_ASSERT_EQ(test, 0, memcmp(buf, end - len - off, len));
			KUNIT_ASSERT_EQ(test, 0x5a, buf[len]);
		}
	}
	/* The buffer may be changed on failure, but nothing after it. */
	for (int len = 1; len <= 32; len++) {
		for (int in = 0; in < len; in++) {
			memset(buf, 0x5a, sizeof(buf));
			KUNIT_ASSERT_EQ(test, -EFAULT, copy_from_kernel_nofault(buf, end - in, len));
			KUNIT_ASSERT_EQ(test, 0x5a, buf[len]);
		}
	}
	KUNIT_EXPECT_TRUE(test, !pagefault_disabled());
}

static void to_kernel(struct kunit *test)
{
	char *page = kernel_page(test), *end = page + PAGE_SIZE;
	char buf[32];

	for (int i = 0; i < sizeof(buf); i++)
		buf[i] = 0x80 + i;
	for (int len = 0; len <= 32; len++) {
		memset(page, 0x5a, PAGE_SIZE);
		KUNIT_ASSERT_EQ(test, 0, copy_to_kernel_nofault(end - len, buf, len));
		KUNIT_ASSERT_EQ(test, 0, memcmp(end - len, buf, len));
		KUNIT_ASSERT_EQ(test, 0x5a, *(end - len - 1));
	}
	for (int len = 1; len <= 32; len++)
		for (int in = 0; in < len; in++)
			KUNIT_ASSERT_EQ(test, -EFAULT, copy_to_kernel_nofault(end - in, buf, len));
	KUNIT_EXPECT_TRUE(test, !pagefault_disabled());
}

static void string_from_kernel(struct kunit *test)
{
	char *end = kernel_page(test) + PAGE_SIZE;
	char buf[16];

	strscpy(end - 6, "hello", 6);
	KUNIT_EXPECT_EQ(test, 6, strncpy_from_kernel_nofault(buf, end - 6, sizeof(buf)));
	KUNIT_EXPECT_STREQ(test, "hello", buf);
	KUNIT_EXPECT_EQ(test, 6, strncpy_from_kernel_nofault(buf, end - 6, 6));
	KUNIT_EXPECT_STREQ(test, "hello", buf);
	KUNIT_EXPECT_EQ(test, 3, strncpy_from_kernel_nofault(buf, end - 6, 3));
	KUNIT_EXPECT_STREQ(test, "he", buf);
	KUNIT_EXPECT_EQ(test, 1, strncpy_from_kernel_nofault(buf, end - 6, 1));
	KUNIT_EXPECT_STREQ(test, "", buf);
	buf[0] = 'x';
	KUNIT_EXPECT_EQ(test, 0, strncpy_from_kernel_nofault(buf, end - 6, 0));
	KUNIT_EXPECT_EQ(test, 0, strncpy_from_kernel_nofault(buf, end - 6, -1));
	KUNIT_EXPECT_EQ(test, 'x', buf[0]);
	/* No NUL before the unmapped page: what was read is terminated. */
	end[-1] = '!';
	KUNIT_EXPECT_EQ(test, -EFAULT, strncpy_from_kernel_nofault(buf, end - 6, sizeof(buf)));
	KUNIT_EXPECT_STREQ(test, "hello!", buf);
	KUNIT_EXPECT_TRUE(test, !pagefault_disabled());
}

static void user_memory(struct kunit *test)
{
	char buf[16] = "0123456789abcde", back[16];
	unsigned long addr;
	char __user *end;

	addr = kunit_vm_mmap(test, NULL, 0, 2 * PAGE_SIZE, PROT_READ | PROT_WRITE,
			     MAP_ANONYMOUS | MAP_PRIVATE, 0);
	KUNIT_ASSERT_NE(test, 0, addr);
	KUNIT_ASSERT_LT(test, addr, (unsigned long)TASK_SIZE);
	end = (char __user *)addr + PAGE_SIZE;

	/* Neither page is present yet, and these must not bring one in. */
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_from_user_nofault(back, end - 16, 16));
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_to_user_nofault(end - 16, buf, 16));
	KUNIT_EXPECT_EQ(test, -EFAULT, strncpy_from_user_nofault(back, end - 16, 16));
	KUNIT_EXPECT_EQ(test, 0, strnlen_user_nofault(end - 16, 16));

	/* Bring in the first page only. */
	KUNIT_ASSERT_EQ(test, 0, copy_to_user(end - 16, buf, 16));
	KUNIT_EXPECT_EQ(test, 0, copy_from_user_nofault(back, end - 16, 16));
	KUNIT_EXPECT_STREQ(test, buf, back);
	KUNIT_EXPECT_EQ(test, 0, copy_to_user_nofault(end - 16, buf, 16));
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_from_user_nofault(back, end - 8, 16));
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_to_user_nofault(end - 8, buf, 16));
	KUNIT_EXPECT_EQ(test, 0, copy_to_user_nofault(end - 16, buf, 16));
	KUNIT_EXPECT_EQ(test, 16, strncpy_from_user_nofault(back, end - 16, 16));
	KUNIT_EXPECT_STREQ(test, buf, back);
	KUNIT_EXPECT_EQ(test, 4, strncpy_from_user_nofault(back, end - 16, 4));
	KUNIT_EXPECT_STREQ(test, "012", back);
	KUNIT_EXPECT_EQ(test, 0, strncpy_from_user_nofault(back, end - 16, 0));
	KUNIT_EXPECT_EQ(test, 16, strnlen_user_nofault(end - 16, 100));
	KUNIT_EXPECT_GT(test, strnlen_user_nofault(end - 16, 4), 4);

	/* Kernel addresses are not user addresses. */
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_from_user_nofault(back, (void __user *)buf, 16));
	KUNIT_EXPECT_EQ(test, -EFAULT, copy_to_user_nofault((void __user *)back, buf, 16));
	KUNIT_EXPECT_TRUE(test, !pagefault_disabled());
}

static struct kunit_case maccess_test_cases[] = {
	KUNIT_CASE(from_kernel),
	KUNIT_CASE(to_kernel),
	KUNIT_CASE(string_from_kernel),
	KUNIT_CASE(user_memory),
	{}
};

static struct kunit_suite maccess_test_suite = {
	.name = "maccess",
	.test_cases = maccess_test_cases,
};
kunit_test_suite(maccess_test_suite);
