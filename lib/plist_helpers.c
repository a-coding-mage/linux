// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native parts of the Rust plist with CONFIG_DEBUG_PLIST: the warning and the
 * boot-time test of lib/plist.c. The list is in lib/plist.rs.
 */
#include <linux/bug.h>
#include <linux/ktime.h>
#include <linux/plist.h>
#include <linux/sched.h>
#include <linux/sched/clock.h>
#include <linux/module.h>
#include <linux/init.h>

void lupos_plist_report(struct list_head *t, struct list_head *p,
			struct list_head *n);

void lupos_plist_report(struct list_head *t, struct list_head *p,
			struct list_head *n)
{
	WARN(1, "top: %p, n: %p, p: %p\n"
			"prev: %p, n: %p, p: %p\n"
			"next: %p, n: %p, p: %p\n",
			 t, t->next, t->prev,
			p, p->next, p->prev,
			n, n->next, n->prev);
}

static struct plist_head test_head;

static struct plist_node __initdata test_node[241];

static void __init plist_test_check(int nr_expect)
{
	struct plist_node *first, *prio_pos, *node_pos;

	if (plist_head_empty(&test_head)) {
		BUG_ON(nr_expect != 0);
		return;
	}

	prio_pos = first = plist_first(&test_head);
	plist_for_each(node_pos, &test_head) {
		if (nr_expect-- < 0)
			break;
		if (node_pos == first)
			continue;
		if (node_pos->prio == prio_pos->prio) {
			BUG_ON(!list_empty(&node_pos->prio_list));
			continue;
		}

		BUG_ON(prio_pos->prio > node_pos->prio);
		BUG_ON(prio_pos->prio_list.next != &node_pos->prio_list);
		prio_pos = node_pos;
	}

	BUG_ON(nr_expect != 0);
	BUG_ON(prio_pos->prio_list.next != &first->prio_list);
}

static void __init plist_test_requeue(struct plist_node *node)
{
	plist_requeue(node, &test_head);

	if (node != plist_last(&test_head))
		BUG_ON(node->prio == plist_next(node)->prio);
}

static int  __init plist_test(void)
{
	int nr_expect = 0, i, loop;
	unsigned int r = local_clock();

	printk(KERN_DEBUG "start plist test\n");
	plist_head_init(&test_head);
	for (i = 0; i < ARRAY_SIZE(test_node); i++)
		plist_node_init(test_node + i, 0);

	for (loop = 0; loop < 1000; loop++) {
		r = r * 193939 % 47629;
		i = r % ARRAY_SIZE(test_node);
		if (plist_node_empty(test_node + i)) {
			r = r * 193939 % 47629;
			test_node[i].prio = r % 99;
			plist_add(test_node + i, &test_head);
			nr_expect++;
		} else {
			plist_del(test_node + i, &test_head);
			nr_expect--;
		}
		plist_test_check(nr_expect);
		if (!plist_node_empty(test_node + i)) {
			plist_test_requeue(test_node + i);
			plist_test_check(nr_expect);
		}
	}

	for (i = 0; i < ARRAY_SIZE(test_node); i++) {
		if (plist_node_empty(test_node + i))
			continue;
		plist_del(test_node + i, &test_head);
		nr_expect--;
		plist_test_check(nr_expect);
	}

	printk(KERN_DEBUG "end plist test\n");

	/* Worst case test for plist_add() */
	unsigned int test_data[241];

	for (i = 0; i < ARRAY_SIZE(test_data); i++)
		test_data[i] = i;

	ktime_t start, end, time_elapsed = 0;

	plist_head_init(&test_head);

	for (i = 0; i < ARRAY_SIZE(test_node); i++) {
		plist_node_init(test_node + i, 0);
		test_node[i].prio = test_data[i];
	}

	for (i = 0; i < ARRAY_SIZE(test_node); i++) {
		if (plist_node_empty(test_node + i)) {
			start = ktime_get();
			plist_add(test_node + i, &test_head);
			end = ktime_get();
			time_elapsed += (end - start);
		}
	}

	pr_debug("plist_add worst case test time elapsed %lld\n", time_elapsed);
	return 0;
}

module_init(plist_test);
