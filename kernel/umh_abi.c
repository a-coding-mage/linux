// SPDX-License-Identifier: GPL-2.0-only
/*
 * Inactive signature-only entry adapter. The public native callback signature
 * remains exactly include/linux/umh.h; all setup policy remains in umh.rs.
 */
#include "umh_native_bindings.h"
#include <linux/export.h>

struct subprocess_info *call_usermodehelper_setup(const char *path, char **argv,
		char **envp, gfp_t gfp_mask,
		int (*init)(struct subprocess_info *info, struct cred *new),
		void (*cleanup)(struct subprocess_info *info), void *data)
{
	const struct lupos_umh_callbacks callbacks = {
		.init = init,
		.cleanup = cleanup,
	};

	return lupos_umh_setup_body(path, argv, envp, gfp_mask, &callbacks, data);
}

/* Export records for the entry points of umh.c. All but
 * call_usermodehelper_setup() are Rust body symbols, not C forwarding wrappers.
 */
EXPORT_SYMBOL_GPL(usermodehelper_read_trylock);
EXPORT_SYMBOL_GPL(usermodehelper_read_lock_wait);
EXPORT_SYMBOL_GPL(usermodehelper_read_unlock);
EXPORT_SYMBOL(call_usermodehelper_setup);
EXPORT_SYMBOL(call_usermodehelper_exec);
EXPORT_SYMBOL(call_usermodehelper);
