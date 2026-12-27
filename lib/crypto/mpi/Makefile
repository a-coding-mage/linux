# SPDX-License-Identifier: GPL-2.0
#
# MPI multiprecision maths library (from gpg)
#

obj-$(CONFIG_MPILIB) = mpi.o

ifeq ($(CONFIG_RUST_MPILIB),y)
mpi-provider := mpi_rust.o mpi_helpers.o
else
mpi-provider := \
	generic_mpih-lshift.o		\
	generic_mpih-mul1.o		\
	generic_mpih-mul2.o		\
	generic_mpih-mul3.o		\
	generic_mpih-rshift.o		\
	generic_mpih-sub1.o		\
	generic_mpih-add1.o		\
	mpih-cmp.o			\
	mpi-add.o			\
	mpi-bit.o			\
	mpi-cmp.o			\
	mpi-sub-ui.o			\
	mpi-div.o			\
	mpi-mod.o			\
	mpi-mul.o			\
	mpih-div.o			\
	mpih-mul.o			\
	mpi-pow.o			\
	mpiutil.o
endif

mpi-y = \
	$(mpi-provider)			\
	mpicoder.o
