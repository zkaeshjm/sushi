	.text
	.file	"generic_tree_generic.ll"
	.globl	__sgeneric__tree_2emake__tree   # -- Begin function __sgeneric__tree_2emake__tree
	.p2align	4, 0x90
	.type	__sgeneric__tree_2emake__tree,@function
__sgeneric__tree_2emake__tree:          # @__sgeneric__tree_2emake__tree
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
	callq	__sgeneric__tree_2emake__tree@PLT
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
	callq	__sgeneric__tree_2emake__tree@PLT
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
	.size	__sgeneric__tree_2emake__tree, .Lfunc_end0-__sgeneric__tree_2emake__tree
	.cfi_endproc
                                        # -- End function
	.globl	__sgeneric__tree_2emain         # -- Begin function __sgeneric__tree_2emain
	.p2align	4, 0x90
	.type	__sgeneric__tree_2emain,@function
__sgeneric__tree_2emain:                # @__sgeneric__tree_2emain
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
	movl	$100000, %r14d                  # imm = 0x186A0
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB1_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	__sgeneric__tree_2emake__tree@PLT
	movq	32(%rsp), %r15
	movq	24(%rsp), %r12
	movq	8(%rsp), %r13
	movq	16(%rsp), %rbp
	xorl	%edi, %edi
	movq	%r13, %rsi
	movq	%rbp, %rdx
	movq	%r12, %rcx
	movq	%r15, %r8
	callq	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w@PLT
	addq	%rax, %rbx
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______@PLT
	decq	%r14
	jne	.LBB1_1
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
.Lfunc_end1:
	.size	__sgeneric__tree_2emain, .Lfunc_end1-__sgeneric__tree_2emain
	.cfi_endproc
                                        # -- End function
	.globl	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w # -- Begin function __s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w
	.p2align	4, 0x90
	.type	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w,@function
__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w: # @__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w
	.cfi_startproc
# %bb.0:                                # %bb0
	pushq	%r15
	.cfi_def_cfa_offset 16
	pushq	%r14
	.cfi_def_cfa_offset 24
	pushq	%r12
	.cfi_def_cfa_offset 32
	pushq	%rbx
	.cfi_def_cfa_offset 40
	pushq	%rax
	.cfi_def_cfa_offset 48
	.cfi_offset %rbx, -40
	.cfi_offset %r12, -32
	.cfi_offset %r14, -24
	.cfi_offset %r15, -16
	movq	%r8, %r14
	movq	%rdx, %r12
	movq	%rdi, %rbx
	xorl	%r15d, %r15d
	cmpq	$1, %rsi
	jne	.LBB2_2
	.p2align	4, 0x90
.LBB2_4:                                # %bb7
                                        # =>This Inner Loop Header: Depth=1
	movq	(%rcx), %rsi
	movq	8(%rcx), %rdx
	movq	16(%rcx), %rax
	movq	24(%rcx), %r8
	movq	%rbx, %rdi
	movq	%rax, %rcx
	callq	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w@PLT
	movq	(%r14), %rsi
	movq	8(%r14), %rdx
	movq	16(%r14), %rcx
	movq	24(%r14), %r14
	addq	%r15, %r12
	addq	%rax, %r12
	movq	%r12, %r15
	movq	%rdx, %r12
	cmpq	$1, %rsi
	je	.LBB2_4
.LBB2_2:                                # %tailrecurse
	testq	%rsi, %rsi
	jne	.LBB2_3
# %bb.5:                                # %common.ret
	addq	%rbx, %r15
	movq	%r15, %rax
	addq	$8, %rsp
	.cfi_def_cfa_offset 40
	popq	%rbx
	.cfi_def_cfa_offset 32
	popq	%r12
	.cfi_def_cfa_offset 24
	popq	%r14
	.cfi_def_cfa_offset 16
	popq	%r15
	.cfi_def_cfa_offset 8
	retq
.LBB2_3:                                # %bb1
	.cfi_def_cfa_offset 48
	callq	abort@PLT
.Lfunc_end2:
	.size	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w, .Lfunc_end2-__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w
	.cfi_endproc
                                        # -- End function
	.globl	__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________ # -- Begin function __sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________
	.p2align	4, 0x90
	.type	__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________,@function
__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________: # @__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________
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
	callq	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______@PLT
	movq	%rbx, %rdi
	popq	%rbx
	.cfi_def_cfa_offset 8
	jmp	sushi_free_box@PLT              # TAILCALL
.Lfunc_end3:
	.size	__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________, .Lfunc_end3-__sdrop__Boxed__Named______name______generic__tree__Tree______arguments______WholeNumber________
	.cfi_endproc
                                        # -- End function
	.globl	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______ # -- Begin function __sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______
	.p2align	4, 0x90
	.type	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______,@function
__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______: # @__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______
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
	callq	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______@PLT
	movq	%r14, %rdi
	callq	sushi_free_box@PLT
	movq	(%rbx), %rdi
	movq	8(%rbx), %rsi
	movq	16(%rbx), %rdx
	movq	24(%rbx), %rcx
	callq	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______@PLT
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
	.size	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______, .Lfunc_end4-__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______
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
	movl	$100000, %r14d                  # imm = 0x186A0
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB5_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	__sgeneric__tree_2emake__tree@PLT
	movq	32(%rsp), %r15
	movq	24(%rsp), %r12
	movq	8(%rsp), %r13
	movq	16(%rsp), %rbp
	xorl	%edi, %edi
	movq	%r13, %rsi
	movq	%rbp, %rdx
	movq	%r12, %rcx
	movq	%r15, %r8
	callq	__s____sushi__mono____22x67656e657269635f747265652e666f6c645f74726565__1__w@PLT
	addq	%rax, %rbx
	movq	%r13, %rdi
	movq	%rbp, %rsi
	movq	%r12, %rdx
	movq	%r15, %rcx
	callq	__sdrop__Named______name______generic__tree__Tree______arguments______WholeNumber______@PLT
	decq	%r14
	jne	.LBB5_1
# %bb.2:                                # %__sgeneric__tree_2emain.exit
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
