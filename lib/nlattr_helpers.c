// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust netlink attributes: the allocator, the rate-limited messages
 * and the inline functions of socket buffers. The attributes are in lib/nlattr.rs.
 */
#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/printk.h>
#include <linux/sched.h>
#include <linux/skbuff.h>
#include <linux/slab.h>
#include <net/netlink.h>

void *lupos_nla_alloc(size_t size, gfp_t flags);
void lupos_nla_warn_len(int type);
void lupos_nla_warn_leftover(int rem);
void lupos_nla_bug_on(bool condition);
int lupos_nla_tailroom(const struct sk_buff *skb);

static_assert(NLA_UNSPEC == 0 && NLA_U8 == 1 && NLA_U16 == 2 && NLA_U32 == 3 && NLA_U64 == 4);
static_assert(NLA_STRING == 5 && NLA_FLAG == 6 && NLA_MSECS == 7 && NLA_NESTED == 8);
static_assert(NLA_NESTED_ARRAY == 9 && NLA_NUL_STRING == 10 && NLA_BINARY == 11);
static_assert(NLA_S8 == 12 && NLA_S16 == 13 && NLA_S32 == 14 && NLA_S64 == 15);
static_assert(NLA_BITFIELD32 == 16 && NLA_REJECT == 17 && NLA_BE16 == 18 && NLA_BE32 == 19);
static_assert(NLA_SINT == 20 && NLA_UINT == 21 && NLA_TYPE_MAX == 21);
static_assert(NLA_VALIDATE_RANGE == 1 && NLA_VALIDATE_RANGE_WARN_TOO_LONG == 2);
static_assert(NLA_VALIDATE_MIN == 3 && NLA_VALIDATE_MAX == 4 && NLA_VALIDATE_MASK == 5);
static_assert(NLA_VALIDATE_RANGE_PTR == 6 && NLA_VALIDATE_FUNCTION == 7);
static_assert(NL_VALIDATE_TRAILING == 1 && NL_VALIDATE_MAXTYPE == 2 && NL_VALIDATE_UNSPEC == 4);
static_assert(NL_VALIDATE_STRICT_ATTRS == 8 && NL_VALIDATE_NESTED == 16);
static_assert(NL_VALIDATE_STRICT == 31);
static_assert(NLA_HDRLEN == 4 && NLA_ALIGNTO == 4 && NLA_F_NESTED == 1 << 15);
static_assert((u16)NLA_TYPE_MASK == 0x3fff);
static_assert(offsetof(struct nla_bitfield32, value) == 0);
static_assert(offsetof(struct nla_bitfield32, selector) == 4);
static_assert(IS_ENABLED(CONFIG_HAVE_EFFICIENT_UNALIGNED_ACCESS));

void *lupos_nla_alloc(size_t size, gfp_t flags)
{
	return kmalloc(size, flags);
}

void lupos_nla_warn_len(int type)
{
	pr_warn_ratelimited("netlink: '%s': attribute type %d has an invalid length.\n",
			    current->comm, type);
}

void lupos_nla_warn_leftover(int rem)
{
	pr_warn_ratelimited("netlink: %d bytes leftover after parsing attributes in process `%s'.\n",
			    rem, current->comm);
}

void lupos_nla_bug_on(bool condition)
{
	BUG_ON(condition);
}

int lupos_nla_tailroom(const struct sk_buff *skb)
{
	return skb_tailroom(skb);
}
