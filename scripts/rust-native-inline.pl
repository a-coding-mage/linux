#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-2.0-only
# usage: rust-native-inline.pl IN.ll OUT.ll
#        rust-native-inline.pl --owner OWNER.ll OUT.ll
#
# Turn the LLVM IR of a C leaf file into bodies that Clang may inline into the
# Rust owner. Each function becomes available_externally: the leaf's own object
# still provides the symbol, and no code or data is emitted from here.
#
# A function is left out when a second copy could behave differently: it uses the
# file's private variables (static locals, lock classes, once flags) or private
# functions, reads its own return or frame address, is placed in a section, may
# not be inlined, or has no strong stack protector.
#
# LLVM does not inline a C function into one that lacks the effect of
# -fno-delete-null-pointer-checks or -fno-builtin-wcslen. rustc has neither, so
# --owner gives the Rust functions both. They only forbid optimizations.
use strict;
use warnings;

if (@ARGV == 3 && $ARGV[0] eq '--owner') {
	open my $owner, '<', $ARGV[1] or die "$ARGV[1]: $!\n";
	my @lines = <$owner>;
	close $owner;
	my %defined = map { / #(\d+)[^\n]*\{$/ ? ($1 => 1) : () } grep { /^define / } @lines;
	die "no function attributes\n" unless %defined;
	for (@lines) {
		next unless /^attributes #(\d+) = \{/ && $defined{$1};
		s/ \}$/ null_pointer_is_valid "no-builtin-wcslen" }/ or die "unexpected attributes: $_";
	}
	open my $out, '>', $ARGV[2] or die "$ARGV[2]: $!\n";
	print $out @lines;
	close $out or die "$ARGV[2]: $!\n";
	exit 0;
}
die "usage: $0 IN.ll OUT.ll\n" unless @ARGV == 2;
open my $in, '<', $ARGV[0] or die "$ARGV[0]: $!\n";
my $name_re = qr/\@(?:"[^"]*"|[-A-Za-z\$._0-9]+)/;
my (@head, @tail, %global, @globals, @functions, @declares, %attributes);

while (my $line = <$in>) {
	next if $line =~ /^module asm / || $line =~ /^\s*(?:;.*)?$/;
	if ($line =~ /^define /) {
		my ($name) = $line =~ /($name_re)\(/ or die "unnamed function: $line";
		my $body = '';
		while (1) {
			my $next = <$in> // die "unterminated function $name\n";
			$body .= $next;
			last if $next eq "}\n";
		}
		push @functions, { name => $name, define => $line, body => $body };
	} elsif ($line =~ /^declare /) {
		push @declares, $line;
	} elsif ($line =~ /^($name_re) = /) {
		$global{$1} = $line;
		push @globals, $1;
	} elsif ($line =~ /^attributes #(\d+) = \{(.*)\}$/) {
		$attributes{$1} = $2;
		push @tail, $line;
	} elsif ($line =~ /^!/) {
		push @tail, $line;
	} elsif ($line =~ /^(?:source_filename|target |%)/) {
		push @head, $line;
	} elsif ($line !~ /^\$/) {
		die "unexpected IR: $line";
	}
}
close $in;

# The type is the first token after global/constant; brackets may nest.
sub global_type {
	my ($text) = @_;
	my ($depth, $quoted, $i) = (0, 0, 0);
	for (; $i < length $text; $i++) {
		my $c = substr $text, $i, 1;
		if ($c eq '"') { $quoted = !$quoted; next; }
		next if $quoted;
		if ($c =~ /[\[\{<(]/) { $depth++; }
		elsif ($c =~ /[\]\}>)]/) { $depth--; }
		elsif ($c =~ /[ ,\n]/ && !$depth) { last; }
	}
	return substr $text, 0, $i;
}

my (%local, %out);
for my $name (@globals) {
	my $line = $global{$name};
	if ($line =~ / = external /) {
		$out{$name} = $line;
	} elsif ($line =~ / = private unnamed_addr constant / && $line !~ /, section / &&
		 (() = $line =~ /$name_re/g) == 1) {
		$out{$name} = $line;	# a string or lookup table
	} elsif ($line =~ / = (?:internal|private|appending) /) {
		$local{$name} = 1;
	} elsif ($line =~ / = (.*?)\b(global|constant) (.*)$/s) {
		my ($qualifiers, $kind, $rest) = ($1, $2, $3);
		$qualifiers =~ s/\b(?:common|weak|weak_odr) //;
		my $type = global_type($rest);
		my ($align) = $rest =~ /(, align \d+)[^"]*$/;
		$out{$name} = "$name = external $qualifiers$kind $type" . ($align // '') . "\n";
	} else {
		$local{$name} = 1;	# an alias
	}
}
for my $fn (@functions) {
	$local{$fn->{name}} = 1 if $fn->{define} =~ /^define (?:internal|private) /;
}

my (%defined, @kept);
for my $fn (@functions) {
	$defined{$fn->{name}} = $fn;
	next if $local{$fn->{name}} || $fn->{define} !~ /^define dso_local /;
	next if $fn->{define} =~ / (?:section|partition|comdat|prologue|prefix|personality)\b/;
	my ($id) = $fn->{define} =~ / #(\d+)[^\n]*\{$/ or next;
	my $attrs = $attributes{$id} // die "missing attributes #$id\n";
	next if $attrs !~ /\bsspstrong\b/ || $attrs =~ /\b(?:noinline|naked|optnone|returns_twice)\b/;
	next if $fn->{body} =~ /\@llvm\.(?:returnaddress|frameaddress|addressofreturnaddress)|\bblockaddress\(/;
	next if grep { $local{$_} } $fn->{body} =~ /$name_re/g;
	push @kept, $fn;
	$fn->{kept} = 1;
}

my %used = map { $_ => 1 } map { $_->{body} =~ /$name_re/g } @kept;
open my $file, '>', $ARGV[1] or die "$ARGV[1]: $!\n";
print $file @head;
print $file map { $out{$_} } grep { $used{$_} && $out{$_} } @globals;
for my $line (@declares) {
	my ($name) = $line =~ /($name_re)\(/ or die "unnamed declaration: $line";
	print $file $line if $used{$name};
}
for my $fn (@functions) {
	my $define = $fn->{define};
	if ($fn->{kept}) {
		$define =~ s/^define dso_local /define available_externally dso_local /;
		print $file $define, $fn->{body};
	} elsif ($used{$fn->{name}}) {
		$define =~ s/^define (?:(?:weak|weak_odr|linkonce|linkonce_odr) )?(.*?)( section "[^"]*")?( align \d+)?(?: ![a-z_]+ !\d+)* \{$/declare $1/;
		print $file $define;
	}
}
print $file @tail;
close $file or die "$ARGV[1]: $!\n";
