#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records the rows Koha leaves for what the switch reads of EDIFACT (evolution roadmap item W7-08,
# last part): `file_transports`, `vendor_edi_accounts` and `edifact_ean`, each saved as its page
# saves it, and the account and the code Koha itself takes for the order of a vendor.
#
# Every row is inserted inside one transaction that is undone at the end, so none is kept and only
# the next ids move on. The vendors, the servers and the passwords are invented. Nothing is ever
# connected to: the job that tries a server is not queued, and no key goes to the disk. Run it on
# the disposable oracle only, feeding it to `koha-shell <instance>` on its standard input.
use Modern::Perl;
use C4::Context;
use Koha::Database;
use Koha::File::Transport;
use Koha::File::Transport::FTP;
use Koha::File::Transport::Local;
use Koha::File::Transport::SFTP;

my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
{
    no warnings qw( redefine once );
    require Koha::BackgroundJob;
    require Koha::BackgroundJob::TestTransport;
    *Koha::BackgroundJob::enqueue                         = sub { return };
    *Koha::BackgroundJob::TestTransport::enqueue          = sub { return };
    *Koha::File::Transport::SFTP::_post_store_trigger     = sub { return };
}
say "# Koha " . C4::Context->preference('Version') . " on the oracle: tools/koha-parity/edifact_accounts.pl";

my $cell = sub {
    my ($value) = @_;
    return 'NULL' unless defined $value;
    $value =~ s/\r/\\r/g;
    $value =~ s/\n/\\n/g;
    return "'$value'";
};
# The columns of a row, by name; a secret says only whether it is there and is not what was typed.
my $row = sub {
    my ( $kind, $case, $table, $key, $id, $named ) = @_;
    my $one = $dbh->selectrow_hashref( "SELECT * FROM $table WHERE $key = ?", {}, $id );
    my $value = sub {
        my ($column) = @_;
        my $it = $one->{$column};
        return defined $it ? ( $it =~ /SEGREDO/ ? 'in the open' : $it eq '' ? "''" : 'closed' ) : 'NULL'
            if $column eq 'password' || $column eq 'key_file';
        return $named->{$column}{$it} // '?' if defined $it && $named->{$column};
        return $cell->($it);
    };
    say join "\t", $kind, $case, join ' ', map { "$_=" . $value->($_) } sort grep { $_ ne $key } keys %$one;
};

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $_ ) for qw( FICTEDA FICTEDB );
    my %vendor;
    for my $name (qw( um dois tres )) {
        $dbh->do( q{INSERT INTO aqbooksellers (name, active) VALUES (?, 1)}, {}, "Fornecedor Ficticio $name" );
        $vendor{$name} = $dbh->last_insert_id( undef, undef, 'aqbooksellers', undef );
    }
    $dbh->do(q{INSERT INTO aqbudgetperiods (budget_period_startdate, budget_period_enddate, budget_period_active, budget_period_description) VALUES ('2026-01-01', '2026-12-31', 1, 'Ficticio')});
    my $period = $dbh->last_insert_id( undef, undef, 'aqbudgetperiods', undef );
    $dbh->do( q{INSERT INTO aqbudgets (budget_code, budget_name, budget_amount, budget_period_id) VALUES ('FICTFRETE', 'Entregas', 100, ?)}, {}, $period );
    my $fund = $dbh->last_insert_id( undef, undef, 'aqbudgets', undef );

    say "# transport\tcase\tthe columns of file_transports, but the id";
    my %transport;
    my $server = sub {
        my ( $case, %said ) = @_;
        # What is not said stays as the table has it. admin/file_transports.pl names every column:
        # an unticked `passive` is 0, an empty folder NULL and `status` ''.
        my $one = Koha::File::Transport->new( { name => "Ficticio $case", %said } )->store;
        $transport{$case} = $one->id;
        $row->( 'transport', $case, 'file_transports', 'file_transport_id', $one->id, {} );
    };
    my $at = 'edi.example.org';
    $server->( 'password', host => $at, transport => 'sftp', user_name => 'biblioteca', password => 'SEGREDO', auth_mode => 'password', download_directory => '/saida', upload_directory => '/entrada/' );
    $server->( 'key', host => $at, port => 2222, transport => 'sftp', user_name => 'biblioteca', key_file => "SEGREDO\nDE CHAVE\n", auth_mode => 'key_file' );
    $server->( 'passive', host => $at, port => 21, transport => 'ftp', passive => 1, user_name => 'biblioteca', password => 'SEGREDO', auth_mode => 'password', download_directory => '', upload_directory => '' );
    $server->( 'active', host => $at, port => 21, transport => 'ftp', passive => 0, user_name => 'biblioteca', password => 'SEGREDO', auth_mode => 'password' );
    $server->( 'nobody', host => $at, transport => 'ftp', auth_mode => 'noauth' );
    $server->( 'local', transport => 'local', auth_mode => 'noauth', download_directory => '/tmp/saida', upload_directory => '/tmp/entrada' );

    say "# account\tcase\tthe columns of vendor_edi_accounts, but the id";
    my %account;
    my %named = (
        vendor_id         => { reverse %vendor },
        file_transport_id => { reverse %transport },
        shipment_budget   => { $fund => 'FICTFRETE' },
    );
    my $open = sub {
        my ( $case, %said ) = @_;
        # As admin/edi_accounts.pl saves it: every field of the form, a box that is not ticked as 0.
        my $one = $schema->resultset('VendorEdiAccount')->create(
            {
                description => "Conta $case", file_transport_id => undef, san => '', standard => 'EUR', quotes_enabled => 0,
                invoices_enabled => 0, orders_enabled => 0, responses_enabled => 0, auto_orders => 0, id_code_qualifier => '14',
                plugin => '', po_is_basketname => 0, %said
            }
        );
        $account{$case} = $one->id;
        $row->( 'account', $case, 'vendor_edi_accounts', 'id', $one->id, \%named );
    };
    $open->( 'whole', vendor_id => $vendor{um}, file_transport_id => $transport{password}, san => '5012340000001', standard => 'BIC',
        quotes_enabled => 1, invoices_enabled => 1, orders_enabled => 1, responses_enabled => 1, auto_orders => 1, po_is_basketname => 1 );
    # The fund of the delivery is on no form of 26.05; older ones and the database have it.
    $dbh->do( 'UPDATE vendor_edi_accounts SET shipment_budget = ? WHERE id = ?', {}, $fund, $account{whole} );
    $row->( 'account', 'whole, with the fund', 'vendor_edi_accounts', 'id', $account{whole}, \%named );
    $open->( 'second of the vendor', vendor_id => $vendor{um}, file_transport_id => $transport{key}, san => '5012340000002', orders_enabled => 1, invoices_enabled => 1 );
    $open->( 'same code', vendor_id => $vendor{dois}, file_transport_id => $transport{passive}, san => '5012340000001', quotes_enabled => 1 );
    $open->( 'nothing ticked', vendor_id => $vendor{dois}, san => '1234567', id_code_qualifier => '31B' );
    $open->( 'no code', vendor_id => $vendor{tres}, quotes_enabled => 1 );
    $open->( 'of a folder', vendor_id => $vendor{tres}, file_transport_id => $transport{local}, san => 'FICT3', id_code_qualifier => '91', quotes_enabled => 1, description => '' );

    say "# code\tcase\tthe columns of edifact_ean, but the id";
    my $code = sub {
        my ( $case, %said ) = @_;
        my $one = $schema->resultset('EdifactEan')->new( { branchcode => undef, description => '', id_code_qualifier => '14', %said } );
        $one->insert;
        $row->( 'code', $case, 'edifact_ean', 'ee_id', $one->ee_id, {} );
    };
    $code->( 'of all', ean => '7890000000001', description => 'Todas' );
    $code->( 'of a branch', ean => '7890000000002', branchcode => 'FICTEDA' );
    $code->( 'second of the branch', ean => '7890000000003', branchcode => 'FICTEDA' );
    $code->( 'the same again', ean => '7890000000001', branchcode => 'FICTEDB', id_code_qualifier => '92' );

    say "# taken\twhat\tcase";
    my %case = reverse %account;
    # As create_edi_order of Koha/EDI.pm looks for the account of the basket's vendor.
    my $of = $schema->resultset('VendorEdiAccount')->search( { vendor_id => $vendor{um} } )->single;
    say join "\t", 'taken', 'the account of the order of a vendor with two', $case{ $of->id };
    # As process_invoice looks for the account of who sent an invoice.
    my $sent = $schema->resultset('VendorEdiAccount')->search( { san => '5012340000001' } )->single;
    say join "\t", 'taken', 'the account of an invoice with the code of two', $case{ $sent->id };
    1;
} or say "# FAILED: $@";
$schema->storage->txn_rollback;
say join "\t", '# left', map { "$_=" . ( $dbh->selectrow_array("SELECT COUNT(*) FROM $_") )[0] } qw( vendor_edi_accounts file_transports edifact_ean );
