	.text
	.file	"generic_ops_generic.ll"
	.globl	__sgeneric__ops_2emain          # -- Begin function __sgeneric__ops_2emain
	.p2align	4, 0x90
	.type	__sgeneric__ops_2emain,@function
__sgeneric__ops_2emain:                 # @__sgeneric__ops_2emain
	.cfi_startproc
# %bb.0:                                # %bb0
	movl	$1, %eax
	xorl	%ecx, %ecx
	movl	$1, %edx
	xorl	%edi, %edi
	jmp	.LBB0_1
	.p2align	4, 0x90
.LBB0_4:                                # %bb2.i
                                        #   in Loop: Header=BB0_1 Depth=1
	xorl	%esi, %esi
.LBB0_5:                                # %__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w.exit
                                        #   in Loop: Header=BB0_1 Depth=1
	addq	%rsi, %rdi
	incq	%rdx
	cmpq	$3000001, %rdx                  # imm = 0x2DC6C1
	je	sushi_show_whole@PLT            # TAILCALL
.LBB0_1:                                # %bb2
                                        # =>This Inner Loop Header: Depth=1
	testb	%cl, %cl
	jne	.LBB0_4
# %bb.2:                                # %bb2
                                        #   in Loop: Header=BB0_1 Depth=1
	testq	%rax, %rax
	movq	%rdx, %rsi
	jne	.LBB0_5
# %bb.3:                                # %bb1.i
	pushq	%rax
	.cfi_def_cfa_offset 16
	callq	abort@PLT
.Lfunc_end0:
	.size	__sgeneric__ops_2emain, .Lfunc_end0-__sgeneric__ops_2emain
	.cfi_endproc
                                        # -- End function
	.globl	__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w # -- Begin function __s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w
	.p2align	4, 0x90
	.type	__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w,@function
__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w: # @__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w
# %bb.0:                                # %bb0
	movl	$1, %eax
	movq	%rdi, %rdx
	retq
.Lfunc_end1:
	.size	__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w, .Lfunc_end1-__s____sushi__mono____16x67656e657269635f6f70732e77726170__1__w
                                        # -- End function
	.globl	__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w # -- Begin function __s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w
	.p2align	4, 0x90
	.type	__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w,@function
__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w: # @__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w
# %bb.0:                                # %bb0
	movq	%rdi, %rax
	retq
.Lfunc_end2:
	.size	__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w, .Lfunc_end2-__s____sushi__mono____20x67656e657269635f6f70732e6964656e74697479__1__w
                                        # -- End function
	.globl	__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww # -- Begin function __s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww
	.p2align	4, 0x90
	.type	__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww,@function
__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww: # @__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww
# %bb.0:                                # %bb0
	movq	%rsi, %rax
	movq	%rdi, %rdx
	retq
.Lfunc_end3:
	.size	__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww, .Lfunc_end3-__s____sushi__mono____21x67656e657269635f6f70732e737761705f70616972__2__ww
                                        # -- End function
	.globl	__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w # -- Begin function __s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w
	.p2align	4, 0x90
	.type	__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w,@function
__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w: # @__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w
	.cfi_startproc
# %bb.0:                                # %bb0
	movq	%rdi, %rax
	testq	%rsi, %rsi
	je	.LBB4_2
# %bb.1:                                # %bb0
	cmpq	$1, %rsi
	movq	%rdx, %rax
	jne	.LBB4_3
.LBB4_2:                                # %common.ret
	retq
.LBB4_3:                                # %bb1
	pushq	%rax
	.cfi_def_cfa_offset 16
	callq	abort@PLT
.Lfunc_end4:
	.size	__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w, .Lfunc_end4-__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w
	.cfi_endproc
                                        # -- End function
	.globl	main                            # -- Begin function main
	.p2align	4, 0x90
	.type	main,@function
main:                                   # @main
	.cfi_startproc
# %bb.0:                                # %entry
	pushq	%rax
	.cfi_def_cfa_offset 16
	movl	$1, %eax
	xorl	%ecx, %ecx
	movl	$1, %edx
	xorl	%edi, %edi
	jmp	.LBB5_1
	.p2align	4, 0x90
.LBB5_4:                                # %bb2.i.i
                                        #   in Loop: Header=BB5_1 Depth=1
	xorl	%esi, %esi
.LBB5_5:                                # %__s____sushi__mono____21x67656e657269635f6f70732e756e777261705f6f72__1__w.exit.i
                                        #   in Loop: Header=BB5_1 Depth=1
	addq	%rsi, %rdi
	incq	%rdx
	cmpq	$3000001, %rdx                  # imm = 0x2DC6C1
	je	.LBB5_6
.LBB5_1:                                # %bb2.i
                                        # =>This Inner Loop Header: Depth=1
	testb	%cl, %cl
	jne	.LBB5_4
# %bb.2:                                # %bb2.i
                                        #   in Loop: Header=BB5_1 Depth=1
	testq	%rax, %rax
	movq	%rdx, %rsi
	jne	.LBB5_5
# %bb.3:                                # %bb1.i.i
	callq	abort@PLT
.LBB5_6:                                # %__sgeneric__ops_2emain.exit
	callq	sushi_show_whole@PLT
	xorl	%eax, %eax
	popq	%rcx
	.cfi_def_cfa_offset 8
	retq
.Lfunc_end5:
	.size	main, .Lfunc_end5-main
	.cfi_endproc
                                        # -- End function
	.section	".note.GNU-stack","",@progbits
