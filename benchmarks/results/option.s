	.text
	.file	"option.ll"
	.globl	__soption_2emain                # -- Begin function __soption_2emain
	.p2align	4, 0x90
	.type	__soption_2emain,@function
__soption_2emain:                       # @__soption_2emain
	.cfi_startproc
# %bb.0:                                # %bb0
	movl	$1, %eax
	movl	$2, %ecx
	xorl	%edi, %edi
	jmp	.LBB0_1
	.p2align	4, 0x90
.LBB0_4:                                # %bb11
                                        #   in Loop: Header=BB0_1 Depth=1
	negq	%rsi
	andq	%rdx, %rsi
	leaq	1(%rdi,%rsi), %rdi
.LBB0_5:                                # %bb3
                                        #   in Loop: Header=BB0_1 Depth=1
	incq	%rcx
	cmpq	$20000002, %rcx                 # imm = 0x1312D02
	je	sushi_show_whole@PLT            # TAILCALL
.LBB0_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	leaq	-2(%rcx), %rdx
	movl	%edx, %esi
	andl	$1, %esi
	movl	$0, %r8d
	cmoveq	%rax, %r8
	testq	%r8, %r8
	je	.LBB0_4
# %bb.2:                                # %bb2
                                        #   in Loop: Header=BB0_1 Depth=1
	je	.LBB0_5
# %bb.3:                                # %bb12
                                        #   in Loop: Header=BB0_1 Depth=1
	addq	%rcx, %rdi
	jmp	.LBB0_5
.Lfunc_end0:
	.size	__soption_2emain, .Lfunc_end0-__soption_2emain
	.cfi_endproc
                                        # -- End function
	.globl	main                            # -- Begin function main
	.p2align	4, 0x90
	.type	main,@function
main:                                   # @main
	.cfi_startproc
# %bb.0:                                # %entry
	movl	$1, %eax
	movl	$2, %ecx
	xorl	%edi, %edi
	jmp	.LBB1_1
	.p2align	4, 0x90
.LBB1_4:                                # %bb11.i
                                        #   in Loop: Header=BB1_1 Depth=1
	negq	%rsi
	andq	%rdx, %rsi
	leaq	1(%rdi,%rsi), %rdi
.LBB1_5:                                # %bb3.i
                                        #   in Loop: Header=BB1_1 Depth=1
	incq	%rcx
	cmpq	$20000002, %rcx                 # imm = 0x1312D02
	je	.LBB1_6
.LBB1_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	leaq	-2(%rcx), %rdx
	movl	%edx, %esi
	andl	$1, %esi
	movl	$0, %r8d
	cmoveq	%rax, %r8
	testq	%r8, %r8
	je	.LBB1_4
# %bb.2:                                # %bb2.i
                                        #   in Loop: Header=BB1_1 Depth=1
	je	.LBB1_5
# %bb.3:                                # %bb12.i
                                        #   in Loop: Header=BB1_1 Depth=1
	addq	%rcx, %rdi
	jmp	.LBB1_5
.LBB1_6:                                # %__soption_2emain.exit
	pushq	%rax
	.cfi_def_cfa_offset 16
	callq	sushi_show_whole@PLT
	xorl	%eax, %eax
	popq	%rcx
	.cfi_def_cfa_offset 8
	retq
.Lfunc_end1:
	.size	main, .Lfunc_end1-main
	.cfi_endproc
                                        # -- End function
	.section	".note.GNU-stack","",@progbits
