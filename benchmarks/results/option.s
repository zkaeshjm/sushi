	.text
	.file	"option.ll"
	.globl	option_main                     # -- Begin function option_main
	.p2align	4, 0x90
	.type	option_main,@function
option_main:                            # @option_main
	.cfi_startproc
# %bb.0:                                # %bb0
	xorl	%edi, %edi
	xorl	%eax, %eax
	jmp	.LBB0_1
	.p2align	4, 0x90
.LBB0_7:                                # %bb11
                                        #   in Loop: Header=BB0_1 Depth=1
	movzbl	%r8b, %r9d
	shlq	$56, %r9
	movzbl	%r8b, %r10d
	shlq	$48, %r10
	orq	%r9, %r10
	movzbl	%r8b, %r9d
	shlq	$40, %r9
	orq	%r10, %r9
	movzbl	%r8b, %r8d
	shlq	$32, %r8
	orq	%r9, %r8
	movzbl	%sil, %esi
	shll	$24, %esi
	orq	%r8, %rsi
	movzbl	%dl, %edx
	shll	$16, %edx
	orq	%rsi, %rdx
	movzbl	%cl, %ecx
	shll	$8, %ecx
	orq	%rdx, %rcx
	movzbl	%al, %edx
	orq	%rcx, %rdx
	leaq	1(%rdi,%rdx), %rdi
.LBB0_8:                                # %bb3
                                        #   in Loop: Header=BB0_1 Depth=1
	incq	%rax
	cmpq	$20000000, %rax                 # imm = 0x1312D00
	je	sushi_show_whole@PLT            # TAILCALL
.LBB0_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	testb	$1, %al
	jne	.LBB0_2
# %bb.3:                                # %bb6
                                        #   in Loop: Header=BB0_1 Depth=1
	movl	$1, %r8d
                                        # implicit-def: $cl
                                        # implicit-def: $dl
                                        # implicit-def: $sil
	testq	%r8, %r8
	jne	.LBB0_5
	jmp	.LBB0_7
	.p2align	4, 0x90
.LBB0_2:                                #   in Loop: Header=BB0_1 Depth=1
	movq	%rax, %rcx
	shrq	$8, %rcx
	movq	%rax, %rdx
	shrq	$16, %rdx
	movq	%rax, %rsi
	shrq	$24, %rsi
	xorl	%r8d, %r8d
	testq	%r8, %r8
	je	.LBB0_7
.LBB0_5:                                # %bb5
                                        #   in Loop: Header=BB0_1 Depth=1
	cmpq	$1, %r8
	jne	.LBB0_8
# %bb.6:                                # %bb12
                                        #   in Loop: Header=BB0_1 Depth=1
	leaq	2(%rdi,%rax), %rdi
	jmp	.LBB0_8
.Lfunc_end0:
	.size	option_main, .Lfunc_end0-option_main
	.cfi_endproc
                                        # -- End function
	.globl	main                            # -- Begin function main
	.p2align	4, 0x90
	.type	main,@function
main:                                   # @main
	.cfi_startproc
# %bb.0:                                # %entry
	xorl	%edi, %edi
	xorl	%eax, %eax
	jmp	.LBB1_1
	.p2align	4, 0x90
.LBB1_7:                                # %bb11.i
                                        #   in Loop: Header=BB1_1 Depth=1
	movzbl	%r8b, %r9d
	shlq	$56, %r9
	movzbl	%r8b, %r10d
	shlq	$48, %r10
	orq	%r9, %r10
	movzbl	%r8b, %r9d
	shlq	$40, %r9
	orq	%r10, %r9
	movzbl	%r8b, %r8d
	shlq	$32, %r8
	orq	%r9, %r8
	movzbl	%sil, %esi
	shll	$24, %esi
	orq	%r8, %rsi
	movzbl	%dl, %edx
	shll	$16, %edx
	orq	%rsi, %rdx
	movzbl	%cl, %ecx
	shll	$8, %ecx
	orq	%rdx, %rcx
	movzbl	%al, %edx
	orq	%rcx, %rdx
	leaq	1(%rdi,%rdx), %rdi
.LBB1_8:                                # %bb3.i
                                        #   in Loop: Header=BB1_1 Depth=1
	incq	%rax
	cmpq	$20000000, %rax                 # imm = 0x1312D00
	je	.LBB1_9
.LBB1_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	testb	$1, %al
	jne	.LBB1_2
# %bb.3:                                # %bb6.i
                                        #   in Loop: Header=BB1_1 Depth=1
	movl	$1, %r8d
                                        # implicit-def: $cl
                                        # implicit-def: $dl
                                        # implicit-def: $sil
	testq	%r8, %r8
	jne	.LBB1_5
	jmp	.LBB1_7
	.p2align	4, 0x90
.LBB1_2:                                #   in Loop: Header=BB1_1 Depth=1
	movq	%rax, %rcx
	shrq	$8, %rcx
	movq	%rax, %rdx
	shrq	$16, %rdx
	movq	%rax, %rsi
	shrq	$24, %rsi
	xorl	%r8d, %r8d
	testq	%r8, %r8
	je	.LBB1_7
.LBB1_5:                                # %bb5.i
                                        #   in Loop: Header=BB1_1 Depth=1
	cmpq	$1, %r8
	jne	.LBB1_8
# %bb.6:                                # %bb12.i
                                        #   in Loop: Header=BB1_1 Depth=1
	leaq	2(%rdi,%rax), %rdi
	jmp	.LBB1_8
.LBB1_9:                                # %option_main.exit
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
