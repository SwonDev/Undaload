#!/usr/bin/perl
# Hace de i2pd en las pruebas: lee sus ajustes, contesta en su puente y habla sin parar por el intermediario.
use strict;
use IO::Select;
use IO::Socket::INET;
use MIME::Base64;
$SIG{PIPE} = 'IGNORE';
my ($ajustes) = map { /^--conf=(.*)/ ? $1 : () } @ARGV;
open my $archivo, '<', $ajustes or die;
my %v;
while (<$archivo>) { $v{$1} //= $2 if /^(\w+) = (.*)/ }
my ($quien, $paso) = $v{proxy} =~ m{^http://(.*)@(.*)$};
my $puente = IO::Socket::INET->new(LocalAddr => "127.0.0.1:$v{port}", Listen => 5, ReuseAddr => 1) or die;
# Por fuera del intermediario: la caja no le tiene que dejar.
IO::Socket::INET->new(PeerAddr => '127.0.0.1:POR_FUERA');
my $sale;
while (1) {
    for (IO::Select->new($puente)->can_read(0.05)) {
        my $c = $_->accept or next;
        sysread $c, my $pregunta, 99;
        syswrite $c, "HELLO REPLY RESULT=OK VERSION=3.3\n";
    }
    if (!$sale || !syswrite $sale, "sigo\n") {
        $sale = IO::Socket::INET->new(PeerAddr => $paso) or next;
        syswrite $sale, "CONNECT 9.9.9.9:4444 HTTP/1.1\r\nProxy-Authorization: Basic " . encode_base64($quien, '') . "\r\n\r\n";
    }
}
