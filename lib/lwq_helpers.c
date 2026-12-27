// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust light-weight queue owner: the configured spinlock,
 * the ordered accesses and the field addresses. The algorithms live in
 * lib/lwq.rs.
 */
#include <linux/lwq.h>

bool lupos_lwq_empty(struct lwq *q);
void lupos_lwq_lock(struct lwq *q);
void lupos_lwq_unlock(struct lwq *q);
struct llist_node **lupos_lwq_ready(struct lwq *q);
struct llist_head *lupos_lwq_new(struct lwq *q);
void lupos_lwq_mark_refill(struct lwq *q);
bool lupos_lwq_llist_empty(const struct llist_head *head);
struct llist_node *lupos_lwq_llist_del_all(struct llist_head *head);

bool lupos_lwq_empty(struct lwq *q)
{
	return lwq_empty(q);
}

void lupos_lwq_lock(struct lwq *q)
	__acquires(&q->lock)
{
	spin_lock(&q->lock);
}

void lupos_lwq_unlock(struct lwq *q)
	__releases(&q->lock)
{
	spin_unlock(&q->lock);
}

struct llist_node **lupos_lwq_ready(struct lwq *q)
{
	return &q->ready;
}

struct llist_head *lupos_lwq_new(struct lwq *q)
{
	return &q->new;
}

void lupos_lwq_mark_refill(struct lwq *q)
{
	smp_store_release(&q->ready, (void *)1);
}

bool lupos_lwq_llist_empty(const struct llist_head *head)
{
	return llist_empty(head);
}

struct llist_node *lupos_lwq_llist_del_all(struct llist_head *head)
{
	return llist_del_all(head);
}
