	.text
	.file	"recursive.ll"
	.globl	recursive_make_tree             # -- Begin function recursive_make_tree
	.p2align	4, 0x90
	.type	recursive_make_tree,@function
recursive_make_tree:                    # @recursive_make_tree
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
	subq	$152, %rsp
	.cfi_def_cfa_offset 208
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
	leaq	120(%rsp), %rdi
	movq	%r12, %rsi
	callq	recursive_make_tree@PLT
	movq	144(%rsp), %rax
	movq	%rax, (%rsp)                    # 8-byte Spill
	movq	136(%rsp), %rax
	movq	%rax, 24(%rsp)                  # 8-byte Spill
	movq	120(%rsp), %r13
	movq	128(%rsp), %rbp
	movl	$32, %edi
	movl	$8, %esi
	callq	sushi_alloc_box@PLT
	movq	%rax, %r15
	movq	%r13, (%rax)
	movq	%rbp, 8(%rax)
	movq	24(%rsp), %rax                  # 8-byte Reload
	movq	%rax, 16(%r15)
	movq	(%rsp), %rax                    # 8-byte Reload
	movq	%rax, 24(%r15)
	leaq	88(%rsp), %rdi
	movq	%r12, %rsi
	callq	recursive_make_tree@PLT
	movq	112(%rsp), %rax
	movq	%rax, (%rsp)                    # 8-byte Spill
	movq	104(%rsp), %r13
	movq	88(%rsp), %rbp
	movq	96(%rsp), %r12
	movl	$32, %edi
	movl	$8, %esi
	callq	sushi_alloc_box@PLT
	movq	%rbp, (%rax)
	movq	%r12, 8(%rax)
	movq	%r13, 16(%rax)
	movq	(%rsp), %rcx                    # 8-byte Reload
	movq	%rcx, 24(%rax)
	movq	%r14, %rcx
	shrq	$8, %rcx
	movq	%rcx, (%rsp)                    # 8-byte Spill
	movq	%r14, %rcx
	shrq	$16, %rcx
	movq	%rcx, 24(%rsp)                  # 8-byte Spill
	movq	%r14, %rcx
	shrq	$24, %rcx
	movq	%rcx, 80(%rsp)                  # 8-byte Spill
	movq	%r14, %rcx
	shrq	$32, %rcx
	movq	%rcx, 72(%rsp)                  # 8-byte Spill
	movq	%r14, %rcx
	shrq	$40, %rcx
	movq	%rcx, 64(%rsp)                  # 8-byte Spill
	movq	%r14, %rcx
	shrq	$48, %rcx
	movq	%rcx, 56(%rsp)                  # 8-byte Spill
	movq	%r14, %rcx
	shrq	$56, %rcx
	movq	%rcx, 48(%rsp)                  # 8-byte Spill
	movl	%r15d, %ecx
	shrl	$8, %ecx
	movl	%ecx, 20(%rsp)                  # 4-byte Spill
	movl	%r15d, %ecx
	shrl	$16, %ecx
	movl	%ecx, 16(%rsp)                  # 4-byte Spill
	movl	%r15d, %ecx
	shrl	$24, %ecx
	movl	%ecx, 12(%rsp)                  # 4-byte Spill
	movq	%r15, %rcx
	shrq	$32, %rcx
	movq	%rcx, 32(%rsp)                  # 8-byte Spill
	movq	%r15, %rcx
	shrq	$40, %rcx
	movq	%r15, %rdx
	shrq	$48, %rdx
	movq	%r15, %rsi
	shrq	$56, %rsi
	movl	%eax, %edi
	shrl	$8, %edi
	movl	%eax, %r8d
	shrl	$16, %r8d
	movl	%eax, %r9d
	shrl	$24, %r9d
	movq	%rax, %r10
	shrq	$32, %r10
	movq	%rax, %r11
	shrq	$40, %r11
	movq	%rax, %rbp
	shrq	$48, %rbp
	movq	%rax, %r12
	shrq	$56, %r12
	movl	$1, %r13d
	movq	%r13, 40(%rsp)                  # 8-byte Spill
	jmp	.LBB0_2
.LBB0_3:                                # %bb2
	xorl	%eax, %eax
	movq	%rax, 40(%rsp)                  # 8-byte Spill
                                        # implicit-def: $r14b
                                        # implicit-def: $al
	movq	%rax, (%rsp)                    # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 24(%rsp)                  # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 80(%rsp)                  # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 72(%rsp)                  # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 64(%rsp)                  # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 56(%rsp)                  # 8-byte Spill
                                        # implicit-def: $al
	movq	%rax, 48(%rsp)                  # 8-byte Spill
                                        # implicit-def: $r15b
                                        # implicit-def: $al
	movl	%eax, 20(%rsp)                  # 4-byte Spill
                                        # implicit-def: $al
	movl	%eax, 16(%rsp)                  # 4-byte Spill
                                        # implicit-def: $al
	movl	%eax, 12(%rsp)                  # 4-byte Spill
                                        # implicit-def: $al
	movq	%rax, 32(%rsp)                  # 8-byte Spill
                                        # implicit-def: $cl
                                        # implicit-def: $dl
                                        # implicit-def: $sil
                                        # implicit-def: $al
                                        # implicit-def: $dil
                                        # implicit-def: $r8b
                                        # implicit-def: $r9b
                                        # implicit-def: $r10b
                                        # implicit-def: $r11b
                                        # implicit-def: $bpl
                                        # implicit-def: $r12b
.LBB0_2:                                # %common.ret
	movq	40(%rsp), %r13                  # 8-byte Reload
	movq	%r13, (%rbx)
	movb	%r14b, 8(%rbx)
	movq	(%rsp), %r14                    # 8-byte Reload
	movb	%r14b, 9(%rbx)
	movq	24(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 10(%rbx)
	movq	80(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 11(%rbx)
	movq	72(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 12(%rbx)
	movq	64(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 13(%rbx)
	movq	56(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 14(%rbx)
	movq	48(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 15(%rbx)
	movb	%r15b, 16(%rbx)
	movl	20(%rsp), %r14d                 # 4-byte Reload
	movb	%r14b, 17(%rbx)
	movl	16(%rsp), %r14d                 # 4-byte Reload
	movb	%r14b, 18(%rbx)
	movl	12(%rsp), %r14d                 # 4-byte Reload
	movb	%r14b, 19(%rbx)
	movq	32(%rsp), %r14                  # 8-byte Reload
	movb	%r14b, 20(%rbx)
	movb	%cl, 21(%rbx)
	movb	%dl, 22(%rbx)
	movb	%sil, 23(%rbx)
	movb	%al, 24(%rbx)
	movb	%dil, 25(%rbx)
	movb	%r8b, 26(%rbx)
	movb	%r9b, 27(%rbx)
	movb	%r10b, 28(%rbx)
	movb	%r11b, 29(%rbx)
	movb	%bpl, 30(%rbx)
	movb	%r12b, 31(%rbx)
	movq	%rbx, %rax
	addq	$152, %rsp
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
	.size	recursive_make_tree, .Lfunc_end0-recursive_make_tree
	.cfi_endproc
                                        # -- End function
	.globl	recursive_total                 # -- Begin function recursive_total
	.p2align	4, 0x90
	.type	recursive_total,@function
recursive_total:                        # @recursive_total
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
	subq	$120, %rsp
	.cfi_def_cfa_offset 176
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movl	%ecx, 56(%rsp)                  # 4-byte Spill
	movl	%edx, 80(%rsp)                  # 4-byte Spill
	movl	%esi, 96(%rsp)                  # 4-byte Spill
	movzbl	320(%rsp), %r13d
	movzbl	312(%rsp), %eax
	movb	%al, 88(%rsp)                   # 1-byte Spill
	movzbl	304(%rsp), %eax
	movb	%al, 72(%rsp)                   # 1-byte Spill
	movzbl	296(%rsp), %eax
	movb	%al, 64(%rsp)                   # 1-byte Spill
	movzbl	288(%rsp), %eax
	movb	%al, 48(%rsp)                   # 1-byte Spill
	movzbl	280(%rsp), %eax
	movb	%al, 40(%rsp)                   # 1-byte Spill
	movzbl	272(%rsp), %eax
	movb	%al, 24(%rsp)                   # 1-byte Spill
	movzbl	264(%rsp), %eax
	movb	%al, 32(%rsp)                   # 1-byte Spill
	movzbl	256(%rsp), %eax
	movb	%al, 16(%rsp)                   # 1-byte Spill
	movzbl	248(%rsp), %eax
	movb	%al, 8(%rsp)                    # 1-byte Spill
	movzbl	240(%rsp), %eax
	movb	%al, (%rsp)                     # 1-byte Spill
	movzbl	232(%rsp), %r11d
	movzbl	224(%rsp), %r14d
	movzbl	216(%rsp), %edx
	movzbl	208(%rsp), %r15d
	movzbl	200(%rsp), %ecx
	movzbl	192(%rsp), %esi
	xorl	%ebp, %ebp
	movzbl	184(%rsp), %r10d
	movzbl	176(%rsp), %ebx
	cmpq	$1, %rdi
	jne	.LBB1_2
	.p2align	4, 0x90
.LBB1_4:                                # %bb7
                                        # =>This Inner Loop Header: Depth=1
	movzbl	%sil, %esi
	movzbl	%r10b, %r10d
	shlq	$56, %rsi
	shlq	$48, %r10
	orq	%rsi, %r10
	movzbl	%bl, %edi
	shlq	$40, %rdi
	orq	%r10, %rdi
	movzbl	%cl, %r12d
	movzbl	%r15b, %esi
	movzbl	%r9b, %r9d
	shlq	$32, %r9
	orq	%rdi, %r9
	movzbl	%dl, %ecx
	movzbl	%r14b, %edx
	movzbl	%r8b, %r8d
	shll	$24, %r8d
	orq	%r9, %r8
	movzbl	%r11b, %edi
	movzbl	(%rsp), %r10d                   # 1-byte Folded Reload
	movzbl	56(%rsp), %r9d                  # 1-byte Folded Reload
	shll	$16, %r9d
	orq	%r8, %r9
	movzbl	8(%rsp), %r8d                   # 1-byte Folded Reload
	movzbl	16(%rsp), %r11d                 # 1-byte Folded Reload
	movzbl	80(%rsp), %ebx                  # 1-byte Folded Reload
	shll	$8, %ebx
	orq	%r9, %rbx
	movzbl	32(%rsp), %r9d                  # 1-byte Folded Reload
	movzbl	24(%rsp), %r14d                 # 1-byte Folded Reload
	movq	%rbp, 24(%rsp)                  # 8-byte Spill
	movzbl	96(%rsp), %ebp                  # 1-byte Folded Reload
	orq	%rbx, %rbp
	movzbl	40(%rsp), %r15d                 # 1-byte Folded Reload
	movzbl	48(%rsp), %ebx                  # 1-byte Folded Reload
	shll	$8, %esi
	orq	%r12, %rsi
	movzbl	64(%rsp), %eax                  # 1-byte Folded Reload
	movzbl	72(%rsp), %r12d                 # 1-byte Folded Reload
	shll	$16, %ecx
	orq	%rsi, %rcx
	movzbl	88(%rsp), %esi                  # 1-byte Folded Reload
	movzbl	%r13b, %r13d
	shll	$24, %edx
	orq	%rcx, %rdx
	shlq	$32, %rdi
	orq	%rdx, %rdi
	shlq	$40, %r10
	shlq	$48, %r8
	shlq	$56, %r11
	orq	%r8, %r11
	orq	%rdi, %r10
	shll	$8, %r14d
	orq	%r9, %r14
	shll	$16, %r15d
	orq	%r14, %r15
	shll	$24, %ebx
	orq	%r15, %rbx
	shlq	$32, %rax
	orq	%rbx, %rax
	shlq	$40, %r12
	shlq	$48, %rsi
	shlq	$56, %r13
	orq	%rsi, %r13
	orq	%rax, %r12
	movq	(%r11,%r10), %rdi
	movl	12(%r11,%r10), %r9d
	movzbl	11(%r11,%r10), %r8d
	movzbl	10(%r11,%r10), %ecx
	movzbl	9(%r11,%r10), %edx
	movl	8(%r11,%r10), %esi
	movzbl	13(%r11,%r10), %eax
	movq	%rax, 96(%rsp)                  # 8-byte Spill
	movzbl	14(%r11,%r10), %eax
	movq	%rax, 88(%rsp)                  # 8-byte Spill
	movzbl	15(%r11,%r10), %eax
	movq	%rax, 80(%rsp)                  # 8-byte Spill
	movl	16(%r11,%r10), %eax
	movq	%rax, 72(%rsp)                  # 8-byte Spill
	movzbl	17(%r11,%r10), %eax
	movq	%rax, 64(%rsp)                  # 8-byte Spill
	movzbl	18(%r11,%r10), %eax
	movq	%rax, 56(%rsp)                  # 8-byte Spill
	movzbl	19(%r11,%r10), %eax
	movq	%rax, 48(%rsp)                  # 8-byte Spill
	movl	20(%r11,%r10), %eax
	movq	%rax, 40(%rsp)                  # 8-byte Spill
	movzbl	21(%r11,%r10), %eax
	movq	%rax, 32(%rsp)                  # 8-byte Spill
	movzbl	22(%r11,%r10), %eax
	movq	%rax, 16(%rsp)                  # 8-byte Spill
	movzbl	23(%r11,%r10), %eax
	movq	%rax, 8(%rsp)                   # 8-byte Spill
	movl	24(%r11,%r10), %eax
	movq	%rax, (%rsp)                    # 8-byte Spill
	movzbl	25(%r11,%r10), %eax
	movq	%rax, 112(%rsp)                 # 8-byte Spill
	movzbl	26(%r11,%r10), %eax
	movq	%rax, 104(%rsp)                 # 8-byte Spill
	movzbl	27(%r11,%r10), %r15d
	movl	28(%r11,%r10), %r14d
	movzbl	29(%r11,%r10), %ebx
	movzbl	30(%r11,%r10), %eax
	movzbl	31(%r11,%r10), %r10d
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%rbx
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	152(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	168(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	64(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	80(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	96(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	120(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	136(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	152(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	168(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	184(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	200(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	216(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	232(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	248(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	recursive_total@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	movq	(%r13,%r12), %rdi
	movzbl	8(%r13,%r12), %ecx
	movl	%ecx, 96(%rsp)                  # 4-byte Spill
	movzbl	9(%r13,%r12), %ecx
	movl	%ecx, 80(%rsp)                  # 4-byte Spill
	movzbl	10(%r13,%r12), %ecx
	movl	%ecx, 56(%rsp)                  # 4-byte Spill
	movzbl	13(%r13,%r12), %ebx
	movzbl	14(%r13,%r12), %r10d
	movzbl	15(%r13,%r12), %esi
	movzbl	16(%r13,%r12), %ecx
	movzbl	17(%r13,%r12), %r15d
	movzbl	18(%r13,%r12), %edx
	movzbl	19(%r13,%r12), %r14d
	movzbl	20(%r13,%r12), %r11d
	movzbl	21(%r13,%r12), %r8d
	movb	%r8b, (%rsp)                    # 1-byte Spill
	movzbl	22(%r13,%r12), %r8d
	movb	%r8b, 8(%rsp)                   # 1-byte Spill
	movzbl	23(%r13,%r12), %r8d
	movb	%r8b, 16(%rsp)                  # 1-byte Spill
	movzbl	24(%r13,%r12), %r8d
	movb	%r8b, 32(%rsp)                  # 1-byte Spill
	addq	24(%rsp), %rbp                  # 8-byte Folded Reload
	movzbl	25(%r13,%r12), %r8d
	movb	%r8b, 24(%rsp)                  # 1-byte Spill
	movzbl	26(%r13,%r12), %r8d
	movb	%r8b, 40(%rsp)                  # 1-byte Spill
	addq	%rax, %rbp
	movzbl	27(%r13,%r12), %eax
	movb	%al, 48(%rsp)                   # 1-byte Spill
	movzbl	28(%r13,%r12), %eax
	movb	%al, 64(%rsp)                   # 1-byte Spill
	movzbl	29(%r13,%r12), %eax
	movb	%al, 72(%rsp)                   # 1-byte Spill
	movzbl	11(%r13,%r12), %r8d
	movzbl	12(%r13,%r12), %r9d
	movzbl	30(%r13,%r12), %eax
	movb	%al, 88(%rsp)                   # 1-byte Spill
	movzbl	31(%r13,%r12), %r13d
	cmpq	$1, %rdi
	je	.LBB1_4
.LBB1_2:                                # %tailrecurse
	testq	%rdi, %rdi
	jne	.LBB1_3
# %bb.5:                                # %common.ret
	movq	%rbp, %rax
	addq	$120, %rsp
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
.LBB1_3:                                # %bb1
	.cfi_def_cfa_offset 176
	callq	abort@PLT
.Lfunc_end1:
	.size	recursive_total, .Lfunc_end1-recursive_total
	.cfi_endproc
                                        # -- End function
	.globl	recursive_main                  # -- Begin function recursive_main
	.p2align	4, 0x90
	.type	recursive_main,@function
recursive_main:                         # @recursive_main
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
	subq	$200, %rsp
	.cfi_def_cfa_offset 256
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movl	$200000, %eax                   # imm = 0x30D40
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB2_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	movq	%rbx, 184(%rsp)                 # 8-byte Spill
	movq	%rax, 192(%rsp)                 # 8-byte Spill
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	recursive_make_tree@PLT
	movq	8(%rsp), %rdi
	movq	%rdi, 176(%rsp)                 # 8-byte Spill
	movl	20(%rsp), %r9d
	movl	%r9d, 60(%rsp)                  # 4-byte Spill
	movzbl	19(%rsp), %r8d
	movl	%r8d, 56(%rsp)                  # 4-byte Spill
	movzbl	18(%rsp), %ecx
	movl	%ecx, 52(%rsp)                  # 4-byte Spill
	movzbl	17(%rsp), %edx
	movl	%edx, 48(%rsp)                  # 4-byte Spill
	movl	16(%rsp), %esi
	movl	%esi, 44(%rsp)                  # 4-byte Spill
	movzbl	21(%rsp), %eax
	movq	%rax, 136(%rsp)                 # 8-byte Spill
	movzbl	22(%rsp), %eax
	movq	%rax, 128(%rsp)                 # 8-byte Spill
	movzbl	23(%rsp), %eax
	movq	%rax, 120(%rsp)                 # 8-byte Spill
	movl	24(%rsp), %eax
	movq	%rax, 112(%rsp)                 # 8-byte Spill
	movzbl	25(%rsp), %eax
	movq	%rax, 104(%rsp)                 # 8-byte Spill
	movzbl	26(%rsp), %eax
	movq	%rax, 96(%rsp)                  # 8-byte Spill
	movzbl	27(%rsp), %eax
	movq	%rax, 88(%rsp)                  # 8-byte Spill
	movl	28(%rsp), %eax
	movq	%rax, 80(%rsp)                  # 8-byte Spill
	movzbl	29(%rsp), %eax
	movq	%rax, 72(%rsp)                  # 8-byte Spill
	movzbl	30(%rsp), %eax
	movq	%rax, 64(%rsp)                  # 8-byte Spill
	movzbl	31(%rsp), %r12d
	movl	32(%rsp), %r15d
	movzbl	33(%rsp), %r13d
	movzbl	34(%rsp), %ebp
	movzbl	35(%rsp), %r14d
	movl	36(%rsp), %ebx
	movq	%rbx, 168(%rsp)                 # 8-byte Spill
	movzbl	37(%rsp), %r11d
	movq	%r11, 160(%rsp)                 # 8-byte Spill
	movzbl	38(%rsp), %r10d
	movq	%r10, 152(%rsp)                 # 8-byte Spill
	movzbl	39(%rsp), %eax
	movq	%rax, 144(%rsp)                 # 8-byte Spill
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%r11
	.cfi_adjust_cfa_offset 8
	pushq	%rbx
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%rbp
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	144(%rsp)                       # 8-byte Folded Reload
	movq	272(%rsp), %rbx                 # 8-byte Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	256(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	272(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	288(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	recursive_total@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	addq	%rax, %rbx
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	movq	184(%rsp), %rdi                 # 8-byte Reload
	movl	52(%rsp), %esi                  # 4-byte Reload
	movl	56(%rsp), %edx                  # 4-byte Reload
	movl	60(%rsp), %ecx                  # 4-byte Reload
	movl	64(%rsp), %r8d                  # 4-byte Reload
	movl	68(%rsp), %r9d                  # 4-byte Reload
	pushq	152(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	168(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	184(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	200(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%rbp
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	144(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	256(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	272(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	288(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	drop_Named___name___recursive_Tree___arguments______@PLT
	movq	352(%rsp), %rax                 # 8-byte Reload
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	decq	%rax
	jne	.LBB2_1
# %bb.2:                                # %bb4
	movq	%rbx, %rdi
	addq	$200, %rsp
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
	.size	recursive_main, .Lfunc_end2-recursive_main
	.cfi_endproc
                                        # -- End function
	.globl	drop_Named___name___recursive_Tree___arguments______ # -- Begin function drop_Named___name___recursive_Tree___arguments______
	.p2align	4, 0x90
	.type	drop_Named___name___recursive_Tree___arguments______,@function
drop_Named___name___recursive_Tree___arguments______: # @drop_Named___name___recursive_Tree___arguments______
	.cfi_startproc
# %bb.0:                                # %bb0
	testq	%rdi, %rdi
	je	.LBB3_1
# %bb.2:                                # %bb4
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
	subq	$168, %rsp
	.cfi_def_cfa_offset 224
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movzbl	248(%rsp), %eax
	movzbl	256(%rsp), %ecx
	shll	$8, %ecx
	orq	%rax, %rcx
	movzbl	264(%rsp), %eax
	shll	$16, %eax
	orq	%rcx, %rax
	movzbl	272(%rsp), %ecx
	shll	$24, %ecx
	orq	%rax, %rcx
	movzbl	280(%rsp), %edx
	shlq	$32, %rdx
	orq	%rcx, %rdx
	movzbl	288(%rsp), %ecx
	shlq	$40, %rcx
	movzbl	296(%rsp), %esi
	shlq	$48, %rsi
	movzbl	304(%rsp), %eax
	shlq	$56, %rax
	orq	%rsi, %rax
	orq	%rdx, %rcx
	leaq	(%rax,%rcx), %rdx
	movq	%rdx, 80(%rsp)                  # 8-byte Spill
	movq	(%rax,%rcx), %rdi
	movl	12(%rax,%rcx), %ebp
	movzbl	11(%rax,%rcx), %r9d
	movzbl	10(%rax,%rcx), %r8d
	movzbl	9(%rax,%rcx), %edx
	movl	8(%rax,%rcx), %esi
	movzbl	13(%rax,%rcx), %r10d
	movq	%r10, 48(%rsp)                  # 8-byte Spill
	movzbl	14(%rax,%rcx), %r10d
	movq	%r10, 40(%rsp)                  # 8-byte Spill
	movzbl	15(%rax,%rcx), %r10d
	movq	%r10, 24(%rsp)                  # 8-byte Spill
	movl	16(%rax,%rcx), %r10d
	movq	%r10, 160(%rsp)                 # 8-byte Spill
	movzbl	17(%rax,%rcx), %r10d
	movq	%r10, 152(%rsp)                 # 8-byte Spill
	movzbl	18(%rax,%rcx), %r10d
	movq	%r10, 144(%rsp)                 # 8-byte Spill
	movzbl	19(%rax,%rcx), %r10d
	movq	%r10, 136(%rsp)                 # 8-byte Spill
	movl	20(%rax,%rcx), %r10d
	movq	%r10, 128(%rsp)                 # 8-byte Spill
	movzbl	21(%rax,%rcx), %r10d
	movq	%r10, 120(%rsp)                 # 8-byte Spill
	movzbl	22(%rax,%rcx), %r10d
	movq	%r10, 112(%rsp)                 # 8-byte Spill
	movzbl	23(%rax,%rcx), %r10d
	movq	%r10, 104(%rsp)                 # 8-byte Spill
	movl	24(%rax,%rcx), %r13d
	movzbl	25(%rax,%rcx), %r12d
	movzbl	26(%rax,%rcx), %r15d
	movzbl	27(%rax,%rcx), %r14d
	movl	28(%rax,%rcx), %ebx
	movzbl	29(%rax,%rcx), %r11d
	movzbl	30(%rax,%rcx), %r10d
	movzbl	31(%rax,%rcx), %eax
	movzbl	312(%rsp), %ecx
	movb	%cl, 8(%rsp)                    # 1-byte Spill
	movzbl	320(%rsp), %ecx
	movb	%cl, 16(%rsp)                   # 1-byte Spill
	movzbl	328(%rsp), %ecx
	movb	%cl, 32(%rsp)                   # 1-byte Spill
	movzbl	336(%rsp), %ecx
	movb	%cl, 56(%rsp)                   # 1-byte Spill
	movzbl	344(%rsp), %ecx
	movb	%cl, 64(%rsp)                   # 1-byte Spill
	movzbl	352(%rsp), %ecx
	movb	%cl, 72(%rsp)                   # 1-byte Spill
	movzbl	360(%rsp), %ecx
	movb	%cl, 88(%rsp)                   # 1-byte Spill
	movzbl	368(%rsp), %ecx
	movb	%cl, 96(%rsp)                   # 1-byte Spill
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	movl	%r8d, %ecx
	movl	%r9d, %r8d
	movl	%ebp, %r9d
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%r11
	.cfi_adjust_cfa_offset 8
	pushq	%rbx
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	256(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	272(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	288(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	184(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	200(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	drop_Named___name___recursive_Tree___arguments______@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	movq	80(%rsp), %rdi                  # 8-byte Reload
	callq	sushi_free_box@PLT
	movzbl	8(%rsp), %eax                   # 1-byte Folded Reload
	movzbl	16(%rsp), %ecx                  # 1-byte Folded Reload
	shll	$8, %ecx
	orq	%rax, %rcx
	movzbl	32(%rsp), %eax                  # 1-byte Folded Reload
	shll	$16, %eax
	orq	%rcx, %rax
	movzbl	56(%rsp), %ecx                  # 1-byte Folded Reload
	shll	$24, %ecx
	orq	%rax, %rcx
	movzbl	64(%rsp), %edx                  # 1-byte Folded Reload
	shlq	$32, %rdx
	orq	%rcx, %rdx
	movzbl	72(%rsp), %ecx                  # 1-byte Folded Reload
	shlq	$40, %rcx
	movzbl	88(%rsp), %esi                  # 1-byte Folded Reload
	shlq	$48, %rsi
	movzbl	96(%rsp), %eax                  # 1-byte Folded Reload
	shlq	$56, %rax
	orq	%rsi, %rax
	orq	%rdx, %rcx
	leaq	(%rax,%rcx), %rdx
	movq	%rdx, 96(%rsp)                  # 8-byte Spill
	movq	(%rax,%rcx), %rdi
	movl	12(%rax,%rcx), %ebp
	movzbl	11(%rax,%rcx), %r9d
	movzbl	10(%rax,%rcx), %r8d
	movzbl	9(%rax,%rcx), %edx
	movl	8(%rax,%rcx), %esi
	movzbl	13(%rax,%rcx), %r10d
	movq	%r10, 88(%rsp)                  # 8-byte Spill
	movzbl	14(%rax,%rcx), %r10d
	movq	%r10, 80(%rsp)                  # 8-byte Spill
	movzbl	15(%rax,%rcx), %r10d
	movq	%r10, 72(%rsp)                  # 8-byte Spill
	movl	16(%rax,%rcx), %r10d
	movq	%r10, 64(%rsp)                  # 8-byte Spill
	movzbl	17(%rax,%rcx), %r10d
	movq	%r10, 56(%rsp)                  # 8-byte Spill
	movzbl	18(%rax,%rcx), %r10d
	movq	%r10, 48(%rsp)                  # 8-byte Spill
	movzbl	19(%rax,%rcx), %r10d
	movq	%r10, 40(%rsp)                  # 8-byte Spill
	movl	20(%rax,%rcx), %r10d
	movq	%r10, 32(%rsp)                  # 8-byte Spill
	movzbl	21(%rax,%rcx), %r10d
	movq	%r10, 24(%rsp)                  # 8-byte Spill
	movzbl	22(%rax,%rcx), %r10d
	movq	%r10, 16(%rsp)                  # 8-byte Spill
	movzbl	23(%rax,%rcx), %r10d
	movq	%r10, 8(%rsp)                   # 8-byte Spill
	movl	24(%rax,%rcx), %r13d
	movzbl	25(%rax,%rcx), %r12d
	movzbl	26(%rax,%rcx), %r15d
	movzbl	27(%rax,%rcx), %r14d
	movl	28(%rax,%rcx), %ebx
	movzbl	29(%rax,%rcx), %r11d
	movzbl	30(%rax,%rcx), %r10d
	movzbl	31(%rax,%rcx), %eax
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	movl	%r8d, %ecx
	movl	%r9d, %r8d
	movl	%ebp, %r9d
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%r11
	.cfi_adjust_cfa_offset 8
	pushq	%rbx
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	80(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	96(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	112(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	128(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	144(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	drop_Named___name___recursive_Tree___arguments______@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	movq	96(%rsp), %rdi                  # 8-byte Reload
	addq	$168, %rsp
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
	jmp	sushi_free_box@PLT              # TAILCALL
.LBB3_1:                                # %common.ret77
	.cfi_restore %rbx
	.cfi_restore %rbp
	.cfi_restore %r12
	.cfi_restore %r13
	.cfi_restore %r14
	.cfi_restore %r15
	retq
.Lfunc_end3:
	.size	drop_Named___name___recursive_Tree___arguments______, .Lfunc_end3-drop_Named___name___recursive_Tree___arguments______
	.cfi_endproc
                                        # -- End function
	.globl	drop_Boxed_Named___name___recursive_Tree___arguments_______ # -- Begin function drop_Boxed_Named___name___recursive_Tree___arguments_______
	.p2align	4, 0x90
	.type	drop_Boxed_Named___name___recursive_Tree___arguments_______,@function
drop_Boxed_Named___name___recursive_Tree___arguments_______: # @drop_Boxed_Named___name___recursive_Tree___arguments_______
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
	movq	(%rdi), %rdi
	movl	12(%rbx), %r9d
	movzbl	11(%rbx), %r8d
	movzbl	10(%rbx), %ecx
	movzbl	9(%rbx), %edx
	movl	8(%rbx), %esi
	movzbl	13(%rbx), %eax
	movq	%rax, 80(%rsp)                  # 8-byte Spill
	movzbl	14(%rbx), %eax
	movq	%rax, 72(%rsp)                  # 8-byte Spill
	movzbl	15(%rbx), %eax
	movq	%rax, 64(%rsp)                  # 8-byte Spill
	movl	16(%rbx), %eax
	movq	%rax, 56(%rsp)                  # 8-byte Spill
	movzbl	17(%rbx), %eax
	movq	%rax, 48(%rsp)                  # 8-byte Spill
	movzbl	18(%rbx), %eax
	movq	%rax, 40(%rsp)                  # 8-byte Spill
	movzbl	19(%rbx), %eax
	movq	%rax, 32(%rsp)                  # 8-byte Spill
	movl	20(%rbx), %eax
	movq	%rax, 24(%rsp)                  # 8-byte Spill
	movzbl	21(%rbx), %eax
	movq	%rax, 16(%rsp)                  # 8-byte Spill
	movzbl	22(%rbx), %eax
	movq	%rax, 8(%rsp)                   # 8-byte Spill
	movzbl	23(%rbx), %eax
	movq	%rax, (%rsp)                    # 8-byte Spill
	movl	24(%rbx), %ebp
	movzbl	25(%rbx), %r13d
	movzbl	26(%rbx), %r12d
	movzbl	27(%rbx), %r15d
	movl	28(%rbx), %r14d
	movzbl	29(%rbx), %r11d
	movzbl	30(%rbx), %r10d
	movzbl	31(%rbx), %eax
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%r11
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	%rbp
	.cfi_adjust_cfa_offset 8
	pushq	72(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	88(%rsp)                        # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	104(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	120(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	136(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	152(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	168(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	184(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	200(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	216(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	232(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	drop_Named___name___recursive_Tree___arguments______@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	movq	%rbx, %rdi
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
	jmp	sushi_free_box@PLT              # TAILCALL
.Lfunc_end4:
	.size	drop_Boxed_Named___name___recursive_Tree___arguments_______, .Lfunc_end4-drop_Boxed_Named___name___recursive_Tree___arguments_______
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
	subq	$200, %rsp
	.cfi_def_cfa_offset 256
	.cfi_offset %rbx, -56
	.cfi_offset %r12, -48
	.cfi_offset %r13, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	movl	$200000, %eax                   # imm = 0x30D40
	xorl	%ebx, %ebx
	.p2align	4, 0x90
.LBB5_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	movq	%rbx, 184(%rsp)                 # 8-byte Spill
	movq	%rax, 192(%rsp)                 # 8-byte Spill
	movl	$6, %esi
	leaq	8(%rsp), %rdi
	callq	recursive_make_tree@PLT
	movq	8(%rsp), %rdi
	movq	%rdi, 176(%rsp)                 # 8-byte Spill
	movl	20(%rsp), %r9d
	movl	%r9d, 60(%rsp)                  # 4-byte Spill
	movzbl	19(%rsp), %r8d
	movl	%r8d, 56(%rsp)                  # 4-byte Spill
	movzbl	18(%rsp), %ecx
	movl	%ecx, 52(%rsp)                  # 4-byte Spill
	movzbl	17(%rsp), %edx
	movl	%edx, 48(%rsp)                  # 4-byte Spill
	movl	16(%rsp), %esi
	movl	%esi, 44(%rsp)                  # 4-byte Spill
	movzbl	21(%rsp), %eax
	movq	%rax, 136(%rsp)                 # 8-byte Spill
	movzbl	22(%rsp), %eax
	movq	%rax, 128(%rsp)                 # 8-byte Spill
	movzbl	23(%rsp), %eax
	movq	%rax, 120(%rsp)                 # 8-byte Spill
	movl	24(%rsp), %eax
	movq	%rax, 112(%rsp)                 # 8-byte Spill
	movzbl	25(%rsp), %eax
	movq	%rax, 104(%rsp)                 # 8-byte Spill
	movzbl	26(%rsp), %eax
	movq	%rax, 96(%rsp)                  # 8-byte Spill
	movzbl	27(%rsp), %eax
	movq	%rax, 88(%rsp)                  # 8-byte Spill
	movl	28(%rsp), %eax
	movq	%rax, 80(%rsp)                  # 8-byte Spill
	movzbl	29(%rsp), %eax
	movq	%rax, 72(%rsp)                  # 8-byte Spill
	movzbl	30(%rsp), %eax
	movq	%rax, 64(%rsp)                  # 8-byte Spill
	movzbl	31(%rsp), %r12d
	movl	32(%rsp), %r15d
	movzbl	33(%rsp), %r13d
	movzbl	34(%rsp), %ebp
	movzbl	35(%rsp), %r14d
	movl	36(%rsp), %ebx
	movq	%rbx, 168(%rsp)                 # 8-byte Spill
	movzbl	37(%rsp), %r11d
	movq	%r11, 160(%rsp)                 # 8-byte Spill
	movzbl	38(%rsp), %r10d
	movq	%r10, 152(%rsp)                 # 8-byte Spill
	movzbl	39(%rsp), %eax
	movq	%rax, 144(%rsp)                 # 8-byte Spill
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	pushq	%rax
	.cfi_adjust_cfa_offset 8
	pushq	%r10
	.cfi_adjust_cfa_offset 8
	pushq	%r11
	.cfi_adjust_cfa_offset 8
	pushq	%rbx
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%rbp
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	144(%rsp)                       # 8-byte Folded Reload
	movq	272(%rsp), %rbx                 # 8-byte Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	256(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	272(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	288(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	recursive_total@PLT
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	addq	%rax, %rbx
	subq	$8, %rsp
	.cfi_adjust_cfa_offset 8
	movq	184(%rsp), %rdi                 # 8-byte Reload
	movl	52(%rsp), %esi                  # 4-byte Reload
	movl	56(%rsp), %edx                  # 4-byte Reload
	movl	60(%rsp), %ecx                  # 4-byte Reload
	movl	64(%rsp), %r8d                  # 4-byte Reload
	movl	68(%rsp), %r9d                  # 4-byte Reload
	pushq	152(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	168(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	184(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	200(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	%r14
	.cfi_adjust_cfa_offset 8
	pushq	%rbp
	.cfi_adjust_cfa_offset 8
	pushq	%r13
	.cfi_adjust_cfa_offset 8
	pushq	%r15
	.cfi_adjust_cfa_offset 8
	pushq	%r12
	.cfi_adjust_cfa_offset 8
	pushq	144(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	160(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	176(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	192(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	208(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	224(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	240(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	256(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	272(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	pushq	288(%rsp)                       # 8-byte Folded Reload
	.cfi_adjust_cfa_offset 8
	callq	drop_Named___name___recursive_Tree___arguments______@PLT
	movq	352(%rsp), %rax                 # 8-byte Reload
	addq	$160, %rsp
	.cfi_adjust_cfa_offset -160
	decq	%rax
	jne	.LBB5_1
# %bb.2:                                # %recursive_main.exit
	movq	%rbx, %rdi
	callq	sushi_show_whole@PLT
	xorl	%eax, %eax
	addq	$200, %rsp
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
