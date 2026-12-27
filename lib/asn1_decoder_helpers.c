// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Messages and module information for the Rust ASN.1 decoder, which is in
 * lib/asn1_decoder.rs.
 */
#include <linux/kernel.h>
#include <linux/module.h>

void lupos_asn1_debug(const char *msg, size_t pc, size_t dp,
		      unsigned char optag, unsigned char tag, size_t len);
void lupos_asn1_stacks_not_empty(unsigned int jsp, unsigned int csp);
void lupos_asn1_reserved_opcode(unsigned int op, size_t pc);

void lupos_asn1_debug(const char *msg, size_t pc, size_t dp,
		      unsigned char optag, unsigned char tag, size_t len)
{
	pr_debug("\nASN1: %s [m=%zu d=%zu ot=%02x t=%02x l=%zu]\n",
		 msg, pc, dp, optag, tag, len);
}

void lupos_asn1_stacks_not_empty(unsigned int jsp, unsigned int csp)
{
	pr_err("ASN.1 decoder error: Stacks not empty at completion (%u, %u)\n",
	       jsp, csp);
}

void lupos_asn1_reserved_opcode(unsigned int op, size_t pc)
{
	pr_err("ASN.1 decoder error: Found reserved opcode (%u) pc=%zu\n",
	       op, pc);
}

MODULE_DESCRIPTION("Decoder for ASN.1 BER/DER/CER encoded bytestream");
MODULE_LICENSE("GPL");
