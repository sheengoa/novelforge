#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: $0 <manuscript.md> [--expected-chapters N] [--min-chars N] [--max-chars N]" >&2
}

if [[ $# -lt 1 ]]; then
  usage
  exit 2
fi

manuscript="$1"
shift
expected_chapters=10
min_chars=7000
max_chars=10000

while [[ $# -gt 0 ]]; do
  case "$1" in
    --expected-chapters)
      if [[ $# -lt 2 ]]; then
        usage
        exit 2
      fi
      expected_chapters="$2"
      shift 2
      ;;
    --min-chars)
      if [[ $# -lt 2 ]]; then
        usage
        exit 2
      fi
      min_chars="$2"
      shift 2
      ;;
    --max-chars)
      if [[ $# -lt 2 ]]; then
        usage
        exit 2
      fi
      max_chars="$2"
      shift 2
      ;;
    *)
      usage
      exit 2
      ;;
  esac
done

if [[ ! -f "${manuscript}" ]]; then
  echo "manuscript_not_found: ${manuscript}" >&2
  exit 2
fi

perl -Mopen=':std,:encoding(UTF-8)' - "${manuscript}" "${expected_chapters}" "${min_chars}" "${max_chars}" <<'PERL'
use strict;
use warnings;

my ($path, $expected_chapters, $min_chars, $max_chars) = @ARGV;
open my $fh, '<', $path or die "cannot_open: $path\n";
local $/;
my $text = <$fh>;

my @parts = split(/^##\s*第\s*\d+\s*章.*$/m, $text);
shift @parts;
my $chapter_count = scalar @parts;

my @errors;
push @errors, "chapter_count expected=$expected_chapters actual=$chapter_count"
    if $chapter_count != $expected_chapters;

my @bodies;
my $english_sequences = 0;
my $long_paragraphs = 0;
my $max_paragraph_chars = 0;
my @chapter_lengths;

for my $chapter (@parts) {
    my @paragraphs = split(/\n\s*\n/, $chapter);
    my @body_paragraphs;
    for my $paragraph (@paragraphs) {
        $paragraph =~ s/^\s+|\s+$//g;
        next if $paragraph eq '';
        next if $paragraph =~ /^#/;
        next if $paragraph =~ /^>/;

        while ($paragraph =~ /[A-Za-z][A-Za-z0-9_ ,.;:!?()'"-]{24,}/g) {
            $english_sequences++;
        }

        my $single_line = $paragraph;
        $single_line =~ s/\n/ /g;
        my $length = length($single_line);
        $max_paragraph_chars = $length if $length > $max_paragraph_chars;
        $long_paragraphs++ if $length > 180;
        push @body_paragraphs, $single_line;
    }
    my $body = join("\n", @body_paragraphs);
    my $normalized_body = normalize($body);
    my $chapter_chars = length($normalized_body);
    push @chapter_lengths, $chapter_chars;
    push @bodies, $body;
}

push @errors, "english_sequences count=$english_sequences" if $english_sequences > 0;
push @errors, "long_paragraphs count=$long_paragraphs max=$max_paragraph_chars"
    if $long_paragraphs > 0;

for my $i (0 .. $#chapter_lengths) {
    my $chapter_chars = $chapter_lengths[$i];
    if ($chapter_chars < $min_chars || $chapter_chars > $max_chars) {
        push @errors, sprintf(
            "chapter_length_out_of_range chapter=%d chars=%d min=%d max=%d",
            $i + 1,
            $chapter_chars,
            $min_chars,
            $max_chars,
        );
    }
}

for my $i (0 .. $#bodies) {
    for my $j ($i + 1 .. $#bodies) {
        my $a = normalize($bodies[$i]);
        my $b = normalize($bodies[$j]);
        next if $a eq '' || $b eq '';
        my $similarity = prefix_similarity($a, $b);
        if ($a eq $b || $similarity >= 0.92) {
            push @errors, sprintf(
                "chapter_similarity_too_high chapter_a=%d chapter_b=%d similarity=%.3f",
                $i + 1,
                $j + 1,
                $similarity,
            );
        }
    }
}

print "chapters=$chapter_count expected_chapters=$expected_chapters\n";
print "chapter_chars_min=$min_chars chapter_chars_max=$max_chars\n";
print "chapter_lengths=", join(",", @chapter_lengths), "\n";
print "english_sequences=$english_sequences\n";
print "long_paragraphs=$long_paragraphs max_paragraph_chars=$max_paragraph_chars\n";

if (@errors) {
    print STDERR join("\n", @errors), "\n";
    exit 1;
}

sub normalize {
    my ($value) = @_;
    $value =~ s/\s+//g;
    return $value;
}

sub prefix_similarity {
    my ($a, $b) = @_;
    my $min = length($a) < length($b) ? length($a) : length($b);
    return 0 if $min == 0;
    my $same = 0;
    for my $idx (0 .. $min - 1) {
        last if substr($a, $idx, 1) ne substr($b, $idx, 1);
        $same++;
    }
    my $max = length($a) > length($b) ? length($a) : length($b);
    return $same / $max;
}
PERL
