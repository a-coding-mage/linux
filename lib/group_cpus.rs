// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 2016 Thomas Gleixner.
 * Copyright (C) 2016-2017 Christoph Hellwig.
 */

use core::ffi::{c_int, c_uint, c_void};
use core::iter::from_fn;
use core::mem::size_of;
use core::ptr::null_mut;

use crate::layout::{cpumask, nodemask_t};
use crate::warn::warn_on_once;

const BITS: usize = usize::BITS as usize;

/// "No CPUs" in `NodeGroups::count`.
const NONE: c_uint = c_uint::MAX;

type Mask = cpumask;

extern "C" {
    static nr_cpu_ids: c_uint;
    static __cpu_possible_mask: Mask;
    static __cpu_present_mask: Mask;

    fn kfree(p: *const c_void);
    fn sort(
        base: *mut c_void,
        num: usize,
        size: usize,
        cmp: unsafe extern "C" fn(*const c_void, *const c_void) -> c_int,
        swap: *const c_void,
    );

    // The allocator, the nodes and the topology, in group_cpus_helpers.c.
    fn lupos_group_cpus_zalloc(nr: usize, size: usize) -> *mut c_void;
    fn lupos_group_cpus_nr_nodes() -> c_uint;
    fn lupos_group_cpus_nodes() -> *const nodemask_t;
    fn lupos_group_cpus_to_node(cpu: c_uint) -> c_uint;
    fn lupos_group_cpus_siblings(cpu: c_uint) -> *const Mask;
    fn lupos_group_cpus_cluster(cpu: c_uint) -> *const Mask;
}

/// The bits below `nr` in a mask, whose words `word` returns.
fn bits_in(nr: c_uint, word: impl Fn(usize) -> usize) -> impl Iterator<Item = c_uint> {
    let mut next = 0;

    from_fn(move || {
        while next < nr as usize {
            let bits = word(next / BITS) >> (next % BITS);
            if bits != 0 {
                let bit = next + bits.trailing_zeros() as usize;
                next = bit + 1;
                return (bit < nr as usize).then_some(bit as c_uint);
            }
            next = (next | (BITS - 1)) + 1;
        }
        None
    })
}

/// Zeroed memory from the allocator, which is freed at the end.
struct Zeroed<T> {
    data: *mut T,
    len: usize,
}

impl<T> Zeroed<T> {
    /// `len` times `T`, for which all zeroes is valid.
    fn new(len: usize) -> Option<Self> {
        // SAFETY: The allocator checks for an overflow.
        let data = unsafe { lupos_group_cpus_zalloc(len, size_of::<T>()) }.cast::<T>();
        if data.is_null() {
            return None;
        }
        Some(Self { data, len })
    }

    fn as_slice(&mut self) -> &mut [T] {
        // SAFETY: The memory has this size and is initialised.
        unsafe { core::slice::from_raw_parts_mut(self.data, self.len) }
    }

    /// The caller must free the memory.
    fn into_raw(self) -> *mut T {
        core::mem::ManuallyDrop::new(self).data
    }
}

impl<T> Drop for Zeroed<T> {
    fn drop(&mut self) {
        // SAFETY: The memory is from the allocator.
        unsafe { kfree(self.data.cast()) };
    }
}

/// `nr_cpu_ids`.
fn nr_cpus() -> c_uint {
    // SAFETY: Only written during early boot.
    unsafe { nr_cpu_ids }
}

/// A copy of a mask that may change at any time.
///
/// # Safety
/// `mask` is valid.
unsafe fn read(mask: *const Mask) -> Mask {
    // SAFETY: Guaranteed by the caller.
    unsafe { mask.read_volatile() }
}

fn empty() -> Mask {
    Mask {
        bits: [0; size_of::<Mask>() / size_of::<usize>()],
    }
}

/// `cpumask_and()` and `cpumask_andnot()`.
fn combine(a: &Mask, b: &Mask, f: impl Fn(usize, usize) -> usize) -> Mask {
    let mut out = empty();
    for (out, (a, b)) in out.bits.iter_mut().zip(a.bits.iter().zip(&b.bits)) {
        *out = f(*a, *b);
    }
    out
}

fn and(a: &Mask, b: &Mask) -> Mask {
    combine(a, b, |a, b| a & b)
}

fn and_not(a: &Mask, b: &Mask) -> Mask {
    combine(a, b, |a, b| a & !b)
}

/// `for_each_cpu()`.
fn cpus(mask: &Mask) -> impl Iterator<Item = c_uint> + '_ {
    bits_in(nr_cpus(), |i| mask.bits[i])
}

/// `cpumask_first()`.
fn first(mask: &Mask) -> Option<c_uint> {
    cpus(mask).next()
}

/// `cpumask_weight()`.
fn weight(mask: &Mask) -> c_uint {
    cpus(mask).count() as c_uint
}

fn set(mask: &mut Mask, cpu: c_uint) {
    mask.bits[cpu as usize / BITS] |= 1 << (cpu as usize % BITS);
}

/// `cpumask_test_and_clear_cpu()`.
fn test_and_clear(mask: &mut Mask, cpu: c_uint) -> bool {
    let word = &mut mask.bits[cpu as usize / BITS];
    let bit = 1 << (cpu as usize % BITS);
    let was_set = *word & bit != 0;

    *word &= !bit;
    was_set
}

/// `grp_spread_init_one()`: move CPUs from `nmsk` to a group.
fn spread_one(group: &mut Mask, nmsk: &mut Mask, mut cpus_per_grp: c_uint) {
    while cpus_per_grp > 0 {
        // Should not happen, but I'm too lazy to think about it
        let Some(cpu) = first(nmsk) else { return };

        test_and_clear(nmsk, cpu);
        set(group, cpu);
        cpus_per_grp -= 1;

        // If the cpu has siblings, use them first
        // SAFETY: The CPU is possible, so it has a mask.
        let siblings = unsafe { read(lupos_group_cpus_siblings(cpu)) };
        for sibling in cpus(&siblings) {
            if cpus_per_grp == 0 {
                break;
            }
            if test_and_clear(nmsk, sibling) {
                set(group, sibling);
                cpus_per_grp -= 1;
            }
        }
    }
}

/// `struct node_groups`: a node, or a cluster.
#[repr(C)]
struct NodeGroups {
    id: c_uint,
    /// The number of CPUs, and later the number of groups.
    count: c_uint,
}

/// `ncpus_cmp_func()`.
unsafe extern "C" fn compare(l: *const c_void, r: *const c_void) -> c_int {
    // SAFETY: sort() passes elements of the array.
    let (l, r) = unsafe {
        (
            (*l.cast::<NodeGroups>()).count,
            (*r.cast::<NodeGroups>()).count,
        )
    };
    l.wrapping_sub(r) as c_int
}

/// `alloc_groups_to_nodes()`.
fn groups_to_nodes(mut numgrps: c_uint, numcpus: c_uint, node_groups: &mut [NodeGroups]) {
    let mut remaining_ncpus = numcpus;

    // SAFETY: The array is valid. All callers get the same order for equal nodes as in C.
    unsafe {
        sort(
            node_groups.as_mut_ptr().cast(),
            node_groups.len(),
            size_of::<NodeGroups>(),
            compare,
            core::ptr::null(),
        );
    }

    // Allocate groups for each node according to the ratio of this
    // node's nr_cpus to remaining un-assigned ncpus. 'numgrps' is
    // bigger than number of active numa nodes. Always start the
    // allocation from the node with minimized nr_cpus.
    //
    // This way guarantees that each active node gets allocated at
    // least one group, and the theory is simple: over-allocation
    // is only done when this node is assigned by one group, so
    // other nodes will be allocated >= 1 groups, since 'numgrps' is
    // bigger than number of numa nodes.
    //
    // One perfect invariant is that number of allocated groups for
    // each node is <= CPU count of this node. The proof is in
    // lib/group_cpus.c.
    for node in node_groups {
        if node.count == NONE {
            continue;
        }

        warn_on_once!(numgrps == 0);

        let ncpus = node.count;
        let ngroups = (numgrps.wrapping_mul(ncpus) / remaining_ncpus).max(1);
        warn_on_once!(ngroups > ncpus);

        node.count = ngroups;

        remaining_ncpus = remaining_ncpus.wrapping_sub(ncpus);
        numgrps = numgrps.wrapping_sub(ngroups);
    }
}

/// `alloc_nodes_groups()`.
///
/// Allocate group number for each node, so that for each node:
///
/// 1) the allocated number is >= 1
///
/// 2) the allocated number is <= active CPU number of this node
///
/// The actual allocated total groups may be less than `numgrps` when
/// active total CPU number is less than `numgrps`.
///
/// Active CPUs means the CPUs in both `cpu_mask` and `node_to_cpumask`
/// for each node.
fn nodes_groups(
    numgrps: c_uint,
    node_to_cpumask: &[Mask],
    cpu_mask: &Mask,
    nodes: &nodemask_t,
    node_groups: &mut [NodeGroups],
) {
    let mut numcpus = 0;

    for (id, node) in node_groups.iter_mut().enumerate() {
        node.id = id as c_uint;
        node.count = NONE;
    }

    for n in nodes_in(nodes, node_to_cpumask) {
        let ncpus = weight(&and(cpu_mask, &node_to_cpumask[n]));
        if ncpus != 0 {
            numcpus += ncpus;
            node_groups[n].count = ncpus;
        }
    }

    groups_to_nodes(numcpus.min(numgrps), numcpus, node_groups);
}

/// `for_each_node_mask()`.
fn nodes_in<'a>(
    nodes: &'a nodemask_t,
    node_to_cpumask: &[Mask],
) -> impl Iterator<Item = usize> + 'a {
    bits_in(node_to_cpumask.len() as c_uint, |i| nodes.bits[i]).map(|n| n as usize)
}

/// The groups, which are filled one after the other, and again from the first.
struct Groups<'a> {
    masks: &'a mut [Mask],
    current: usize,
}

impl Groups<'_> {
    /// `assign_cpus_to_groups()`: put the `ncpus` CPUs in `nmsk` into `ngroups` groups.
    fn assign(&mut self, ncpus: c_uint, nmsk: &mut Mask, ngroups: c_uint) {
        // Account for rounding errors
        let extra_grps = ncpus.wrapping_sub(ngroups.wrapping_mul(ncpus / ngroups));

        // Spread allocated groups on CPUs of the current node
        for v in 0..ngroups {
            // Account for extra groups to compensate rounding errors
            let cpus_per_grp = ncpus / ngroups + c_uint::from(v < extra_grps);

            // wrapping has to be considered given 'startgrp'
            // may start anywhere
            if self.current >= self.masks.len() {
                self.current = 0;
            }
            spread_one(&mut self.masks[self.current], nmsk, cpus_per_grp);
            self.current += 1;
        }
    }
}

/// `alloc_cluster_groups()`: the clusters of a node with their number of groups, or
/// nothing if the CPUs should not be grouped by cluster.
fn cluster_groups(
    ncpus: c_uint,
    ngroups: c_uint,
    node_cpumask: &Mask,
) -> Option<(Zeroed<*const Mask>, Zeroed<NodeGroups>)> {
    let mut msk = *node_cpumask;
    let mut ncluster = 0;

    // Probe how many clusters in this node.
    while let Some(cpu) = first(&msk) {
        // SAFETY: The CPU is possible, so it has a mask.
        let cluster = unsafe { read(lupos_group_cpus_cluster(cpu)) };
        if weight(&cluster) == 0 {
            return None;
        }
        // Clean out CPUs on the same cluster.
        msk = and_not(&msk, &cluster);
        ncluster += 1;
    }

    // If ngroups < ncluster, cross cluster is inevitable, skip.
    if ncluster == 0 || ncluster > ngroups {
        return None;
    }

    // Allocate memory based on cluster number.
    let mut clusters = Zeroed::<*const Mask>::new(ncluster as usize)?;
    let mut groups = Zeroed::<NodeGroups>::new(ncluster as usize)?;

    // Filling cluster info for later process.
    msk = *node_cpumask;
    for (n, (cluster, group)) in clusters
        .as_slice()
        .iter_mut()
        .zip(groups.as_slice())
        .enumerate()
    {
        let Some(cpu) = first(&msk) else { break };
        // SAFETY: The CPU is possible, so it has a mask.
        let mask = unsafe {
            *cluster = lupos_group_cpus_cluster(cpu);
            read(*cluster)
        };
        group.id = n as c_uint;
        group.count = weight(&and(&mask, node_cpumask));
        msk = and_not(&msk, &mask);
    }

    groups_to_nodes(ngroups, ncpus, groups.as_slice());
    Some((clusters, groups))
}

/// `__try_group_cluster_cpus()`: try group CPUs evenly for cluster locality within a NUMA
/// node.
///
/// Return: true if success, false otherwise.
fn try_group_clusters(
    ncpus: c_uint,
    ngroups: c_uint,
    node_cpumask: &Mask,
    out: &mut Groups<'_>,
) -> bool {
    let Some((mut clusters, mut groups)) = cluster_groups(ncpus, ngroups, node_cpumask) else {
        return false;
    };

    for nv in groups.as_slice() {
        // Get the cpus on this cluster.
        // SAFETY: The masks of the topology stay valid.
        let cluster = unsafe { read(clusters.as_slice()[nv.id as usize]) };
        let mut nmsk = and(node_cpumask, &cluster);
        let nc = weight(&nmsk);
        if nc == 0 {
            continue;
        }
        warn_on_once!(nv.count > nc);

        out.assign(nc, &mut nmsk, nv.count);
    }
    true
}

/// `__group_cpus_evenly()`: returns the number of groups that were filled, or nothing
/// without memory.
fn group_evenly(
    startgrp: c_uint,
    node_to_cpumask: &[Mask],
    cpu_mask: &Mask,
    masks: &mut [Mask],
) -> Option<c_uint> {
    let numgrps = masks.len() as c_uint;

    if first(cpu_mask).is_none() {
        return Some(0);
    }

    // get_nodes_in_cpumask(): the number of nodes in the supplied affinity mask
    let mut nodes = nodemask_t {
        bits: [0; size_of::<nodemask_t>() / size_of::<usize>()],
    };
    let mut nr_nodes = 0;
    // SAFETY: The mask is always valid.
    let possible = unsafe { &*lupos_group_cpus_nodes() };
    for n in nodes_in(possible, node_to_cpumask) {
        if first(&and(cpu_mask, &node_to_cpumask[n])).is_some() {
            nodes.bits[n / BITS] |= 1 << (n % BITS);
            nr_nodes += 1;
        }
    }

    // If the number of nodes in the mask is greater than or equal the
    // number of groups we just spread the groups across the nodes.
    if numgrps <= nr_nodes {
        let mut current = startgrp as usize;
        for n in nodes_in(&nodes, node_to_cpumask) {
            // Ensure that only CPUs which are in both masks are set
            let nmsk = and(cpu_mask, &node_to_cpumask[n]);
            masks[current] = combine(&masks[current], &nmsk, |a, b| a | b);
            current += 1;
            if current == masks.len() {
                current = 0;
            }
        }
        return Some(numgrps);
    }

    let mut node_groups = Zeroed::<NodeGroups>::new(node_to_cpumask.len())?;
    let mut out = Groups {
        masks,
        current: startgrp as usize,
    };
    let mut done = 0;

    // allocate group number for each node
    nodes_groups(
        numgrps,
        node_to_cpumask,
        cpu_mask,
        &nodes,
        node_groups.as_slice(),
    );
    for nv in node_groups.as_slice() {
        if nv.count == NONE {
            continue;
        }

        // Get the cpus on this node which are in the mask
        let mut nmsk = and(cpu_mask, &node_to_cpumask[nv.id as usize]);
        let ncpus = weight(&nmsk);
        if ncpus == 0 {
            continue;
        }

        warn_on_once!(nv.count > ncpus);

        if !try_group_clusters(ncpus, nv.count, &nmsk, &mut out) {
            out.assign(ncpus, &mut nmsk, nv.count);
        }
        done += nv.count;
    }
    Some(done)
}

/// Group all CPUs evenly per NUMA/CPU locality.
///
/// `numgrps` is the number of groups, and `nummasks` receives the number of
/// initialized cpumasks.
///
/// Return: cpumask array if successful, NULL otherwise. And each element
/// includes CPUs assigned to this group. nummasks contains the number
/// of initialized masks which can be less than numgrps.
///
/// Try to put close CPUs from viewpoint of CPU and NUMA locality into
/// same group, and run two-stage grouping:
///	1) allocate present CPUs on these groups evenly first
///	2) allocate other possible CPUs on these groups evenly
///
/// We guarantee in the resulted grouping that all CPUs are covered, and
/// no same CPU is assigned to multiple groups
///
/// # Safety
/// `nummasks` is valid.
#[no_mangle]
pub unsafe extern "C" fn group_cpus_evenly(numgrps: c_uint, nummasks: *mut c_uint) -> *mut Mask {
    if numgrps == 0 {
        return null_mut();
    }
    let Some((masks, nr)) = group_all(numgrps) else {
        return null_mut();
    };

    // SAFETY: Guaranteed by the caller.
    unsafe { *nummasks = nr };
    masks.into_raw()
}

/// `group_cpus_evenly()` with at least one group.
fn group_all(numgrps: c_uint) -> Option<(Zeroed<Mask>, c_uint)> {
    // SAFETY: Always safe to call.
    let nr_nodes = unsafe { lupos_group_cpus_nr_nodes() };
    let mut node_to_cpumask = Zeroed::<Mask>::new(nr_nodes as usize)?;
    let node_to_cpumask = node_to_cpumask.as_slice();
    let mut masks = Zeroed::<Mask>::new(numgrps as usize)?;

    // build_node_to_cpumask()
    // SAFETY: The mask is always valid.
    let possible = unsafe { read(&raw const __cpu_possible_mask) };
    for cpu in cpus(&possible) {
        // SAFETY: The CPU is possible.
        let node = unsafe { lupos_group_cpus_to_node(cpu) };
        set(&mut node_to_cpumask[node as usize], cpu);
    }

    // Make a local cache of 'cpu_present_mask', so the two stages
    // spread can observe consistent 'cpu_present_mask' without holding
    // cpu hotplug lock, then we can reduce deadlock risk with cpu
    // hotplug code.
    //
    // Here CPU hotplug may happen when reading `cpu_present_mask`, and
    // we can live with the case because it only affects that hotplug
    // CPU is handled in the 1st or 2nd stage, and either way is correct
    // from API user viewpoint since 2-stage spread is sort of
    // optimization.
    // SAFETY: The mask is always valid.
    let present = unsafe { read(&raw const __cpu_present_mask) };

    // grouping present CPUs first
    let nr_present = group_evenly(0, node_to_cpumask, &present, masks.as_slice())?;

    // Allocate non present CPUs starting from the next group to be
    // handled. If the grouping of present CPUs already exhausted the
    // group space, assign the non present CPUs to the already
    // allocated out groups.
    let curgrp = if nr_present >= numgrps { 0 } else { nr_present };
    let others = and_not(&possible, &present);
    let nr_others = group_evenly(curgrp, node_to_cpumask, &others, masks.as_slice())?;

    Some((masks, numgrps.min(nr_present + nr_others)))
}
