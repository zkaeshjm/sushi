	.text
	.file	"recursive.ll"
	.globl	__srecursive_2emake__tree       # -- Begin function __srecursive_2emake__tree
	.p2align	4, 0x90
	.type	__srecursive_2emake__tree,@function
__srecursive_2emake__tree:              # @__srecursive_2emake__tree
	.cfi_startproc
# %bb.0:                                # %bb0
	pushq	%rbp
	.cfi_def_cfa_offset 16
	pushq	%r15
	.cfi_def_cfa_offset 24
	pushq	%r14
	.cfi_def_cfa_offset 32
	pushq	%r13
	.cfi_def_cfa_offset 40
	pushq	%r12
	.cfi_def_cfa_offset 48
	pushq	%rbx
	.cfi_def_cfa_offset 56
	subq	$88, %rsp
	.cfi_def_cfa_offset 144
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movq	%rdi, %rbx
	testq	%rsi, %rsi
	je	.LBB0_3
# %bb.1:                                # %bb1
	movq	%rsi, %r14
	leaq	-1(%rsi), %r12
	leaq	56(%rsp), %rdi
	movq	%r12, %rsi
	callq	__srecursive_2emake__tree@PLT
	movq	80(%rsp), %rax
	movq	%rax, 8(%rsp)                   # 8-byte Spill
	movq	72(%rsp), %rax
	movq	%rax, 16(%rsp)                  # 8-byte Spill
	movq	56(%rsp), %r13
	movq	64(%rsp), %rbp
	movl	$32, %edi
	movl	$8, %esi
	callq	sushi_alloc_box@PLT
	movq	%rax, %r15
	movq	%r13, (%rax)
	movq	%rbp, 8(%rax)
	movq	16(%rsp), %rax                  # 8-byte Reload
	movq	%rax, 16(%r15)
	movq	8(%rsp), %rax                   # 8-byte Reload
	movq	%rax, 24(%r15)
	leaq	24(%rsp), %rdi
	movq	%r12, %rsi
	callq	__srecursive_2emake__tree@PLT
	movq	48(%rsp), %rax
	movq	%rax, 8(%rsp)                   # 8-byte Spill
	movq	40(%rsp), %r13
	movq	24(%rsp), %rbp
	movq	32(%rsp), %r12
	movl	$32, %edi
	movl	$8, %esi
	callq	sushi_alloc_box@PLT
	movq	%rbp, (%rax)
	movq	%r12, 8(%rax)
	movq	%r13, 16(%rax)
	movq	8(%rsp), %rcx                   # 8-byte Reload
	movq	%rcx, 24(%rax)
	movl	$1, %ecx
	jmp	.LBB0_2
.LBB0_3:                                # %bb2
	xorl	%ecx, %ecx
	xorl	%r14d, %r14d
	xorl	%r15d, %r15d
	xorl	%eax, %eax
.LBB0_2:                                # %common.ret
	movq	%rcx, (%rbx)
	movq	%r14, 8(%rbx)
	movq	%r15, 16(%rbx)
	movq	%rax, 24(%rbx)
	movq	%rbx, %rax
	addq	$88, %rsp
	.cfi_def_cfa_offset 56
	popq	%rbx
	.cfi_def_cfa_offset 48
	popq	%r12
	.cfi_def_cfa_offset 40
	popq	%r13
	.cfi_def_cfa_offset 32
	popq	%r14
	.cfi_def_cfa_offset 24
	popq	%r15
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	retq
.Lfunc_end0:
	.size	__srecursive_2emake__tree, .Lfunc_end0-__srecursive_2emake__tree
	.cfi_endproc
                                        # -- End function
	.globl	__srecursive_2etotal            # -- Begin function __srecursive_2etotal
	.p2align	4, 0x90
	.type	__srecursive_2etotal,@function
__srecursive_2etotal:                   # @__srecursive_2etotal
	.cfi_startproc
# %bb.0:                                # %bb0
	pushq	%r15
	.cfi_def_cfa_offset 16
	pushq	%r14
	.cfi_def_cfa_offset 24
	pushq	%rbx
	.cfi_def_cfa_offset 32
	.cfi_offset %rbx, -32
	.cfi_offset %r14, -24
	.cfi_offset %r15, -16
	movq	%rcx, %rbx
	movq	%rsi, %r14
	xorl	%r15d, %r15d
	cmpq	$1, %rdi
	jne	.LBB1_2
	.p2align	4, 0x90
.LBB1_4:                                # %bb7
                                        # =>This Inner Loop Header: Depth=1
	movq	(%rdx), %rdi
	movq	8(%rdx), %rsi
	movq	16(%rdx), %rax
	movq	24(%rdx), %rcx
	movq	%rax, %rdx
	callq	__srecursive_2etotal@PLT
	movq	(%rbx), %rdi
	movq	8(%rbx), %rcx
	movq	16(%rbx), %rdx
	movq	24(%rbx), %rbx
	addq	%r15, %r14
	addq	%rax, %r14
	movq	%r14, %r15
	movq	%rcx, %r14
	cmpq	$1, %rdi
	je	.LBB1_4
.LBB1_2:                                # %tailrecurse
	testq	%rdi, %rdi
	jne	.LBB1_3
# %bb.5:                                # %common.ret
	movq	%r15, %rax
	popq	%rbx
	.cfi_def_cfa_offset 24
	popq	%r14
	.cfi_def_cfa_offset 16
	popq	%r15
	.cfi_def_cfa_offset 8
	retq
.LBB1_3:                                # %bb1
	.cfi_def_cfa_offset 32
	callq	abort@PLT
.Lfunc_end1:
	.size	__srecursive_2etotal, .Lfunc_end1-__srecursive_2etotal
	.cfi_endproc
                                        # -- End function
	.globl	__srecursive_2emain             # -- Begin function __srecursive_2emain
	.p2align	4, 0x90
	.type	__srecursive_2emain,@function
__srecursive_2emain:                    # @__srecursive_2emain
	.cfi_startproc
# %bb.0:                                # %bb0
	pushq	%rbp
	.cfi_def_cfa_offset 16
	pushq	%r15
	.cfi_def_cfa_offset 24
	pushq	%r14
	.cfi_def_cfa_offset 32
	pushq	%r13
	.cfi_def_cfa_offset 40
	pushq	%r12
	.cfi_def_cfa_offset 48
	pushq	%rbx
	.cfi_def_cfa_offset 56
	subq	$40, %rsp
	.cfi_def_cfa_offset 96
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movl	$200000, %r14d                  # imm = 0x30D40
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB2_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	__srecursive_2emake__tree@PLT
	movq	32(%rsp), %r15
	movq	24(%rsp), %r12
	movq	8(%rsp), %r13
	movq	16(%rsp), %rbp
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__srecursive_2etotal@PLT
	addq	%rax, %rbx
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__sdrop__Named______name______recursive__Tree______arguments____________@PLT
	decq	%r14
	jne	.LBB2_1
# %bb.2:                                # %bb4
	movq	%rbx, %rdi
	addq	$40, %rsp
	.cfi_def_cfa_offset 56
	popq	%rbx
	.cfi_def_cfa_offset 48
	popq	%r12
	.cfi_def_cfa_offset 40
	popq	%r13
	.cfi_def_cfa_offset 32
	popq	%r14
	.cfi_def_cfa_offset 24
	popq	%r15
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	jmp	sushi_show_whole@PLT            # TAILCALL
.Lfunc_end2:
	.size	__srecursive_2emain, .Lfunc_end2-__srecursive_2emain
	.cfi_endproc
                                        # -- End function
	.globl	__sdrop__Boxed__Named______name______recursive__Tree______arguments______________ # -- Begin function __sdrop__Boxed__Named______name______recursive__Tree______arguments______________
	.p2align	4, 0x90
	.type	__sdrop__Boxed__Named______name______recursive__Tree______arguments______________,@function
__sdrop__Boxed__Named______name______recursive__Tree______arguments______________: # @__sdrop__Boxed__Named______name______recursive__Tree______arguments______________
	.cfi_startproc
# %bb.0:                                # %bb0
	pushq	%rbx
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	movq	%rdi, %rbx
	movq	(%rdi), %rdi
	movq	8(%rbx), %rsi
	movq	16(%rbx), %rdx
	movq	24(%rbx), %rcx
	callq	__sdrop__Named______name______recursive__Tree______arguments____________@PLT
	movq	%rbx, %rdi
	popq	%rbx
	.cfi_def_cfa_offset 8
	jmp	sushi_free_box@PLT              # TAILCALL
.Lfunc_end3:
	.size	__sdrop__Boxed__Named______name______recursive__Tree______arguments______________, .Lfunc_end3-__sdrop__Boxed__Named______name______recursive__Tree______arguments______________
	.cfi_endproc
                                        # -- End function
	.globl	__sdrop__Named______name______recursive__Tree______arguments____________ # -- Begin function __sdrop__Named______name______recursive__Tree______arguments____________
	.p2align	4, 0x90
	.type	__sdrop__Named______name______recursive__Tree______arguments____________,@function
__sdrop__Named______name______recursive__Tree______arguments____________: # @__sdrop__Named______name______recursive__Tree______arguments____________
	.cfi_startproc
# %bb.0:                                # %bb0
	testq	%rdi, %rdi
	je	.LBB4_1
# %bb.2:                                # %bb4
	pushq	%r14
	.cfi_def_cfa_offset 16
	pushq	%rbx
	.cfi_def_cfa_offset 24
	pushq	%rax
	.cfi_def_cfa_offset 32
	.cfi_offset %rbx, -24
	.cfi_offset %r14, -16
	movq	%rcx, %rbx
	movq	(%rdx), %rdi
	movq	8(%rdx), %rsi
	movq	16(%rdx), %rax
	movq	24(%rdx), %rcx
	movq	%rdx, %r14
	movq	%rax, %rdx
	callq	__sdrop__Named______name______recursive__Tree______arguments____________@PLT
	movq	%r14, %rdi
	callq	sushi_free_box@PLT
	movq	(%rbx), %rdi
	movq	8(%rbx), %rsi
	movq	16(%rbx), %rdx
	movq	24(%rbx), %rcx
	callq	__sdrop__Named______name______recursive__Tree______arguments____________@PLT
	movq	%rbx, %rdi
	addq	$8, %rsp
	.cfi_def_cfa_offset 24
	popq	%rbx
	.cfi_def_cfa_offset 16
	popq	%r14
	.cfi_def_cfa_offset 8
	jmp	sushi_free_box@PLT              # TAILCALL
.LBB4_1:                                # %common.ret14
	.cfi_restore %rbx
	.cfi_restore %r14
	retq
.Lfunc_end4:
	.size	__sdrop__Named______name______recursive__Tree______arguments____________, .Lfunc_end4-__sdrop__Named______name______recursive__Tree______arguments____________
	.cfi_endproc
                                        # -- End function
	.globl	main                            # -- Begin function main
	.p2align	4, 0x90
	.type	main,@function
main:                                   # @main
	.cfi_startproc
# %bb.0:                                # %entry
	pushq	%rbp
	.cfi_def_cfa_offset 16
	pushq	%r15
	.cfi_def_cfa_offset 24
	pushq	%r14
	.cfi_def_cfa_offset 32
	pushq	%r13
	.cfi_def_cfa_offset 40
	pushq	%r12
	.cfi_def_cfa_offset 48
	pushq	%rbx
	.cfi_def_cfa_offset 56
	subq	$40, %rsp
	.cfi_def_cfa_offset 96
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movl	$200000, %r14d                  # imm = 0x30D40
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB5_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	__srecursive_2emake__tree@PLT
	movq	32(%rsp), %r15
	movq	24(%rsp), %r12
	movq	8(%rsp), %r13
	movq	16(%rsp), %rbp
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__srecursive_2etotal@PLT
	addq	%rax, %rbx
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__sdrop__Named______name______recursive__Tree______arguments____________@PLT
	decq	%r14
	jne	.LBB5_1
# %bb.2:                                # %__srecursive_2emain.exit
	movq	%rbx, %rdi
	callq	sushi_show_whole@PLT
	xorl	%eax, %eax
	addq	$40, %rsp
	.cfi_def_cfa_offset 56
	popq	%rbx
	.cfi_def_cfa_offset 48
	popq	%r12
	.cfi_def_cfa_offset 40
	popq	%r13
	.cfi_def_cfa_offset 32
	popq	%r14
	.cfi_def_cfa_offset 24
	popq	%r15
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	retq
.Lfunc_end5:
	.size	main, .Lfunc_end5-main
	.cfi_endproc
                                        # -- End function
	.section	".note.GNU-stack","",@progbits
