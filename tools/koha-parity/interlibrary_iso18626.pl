#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
# Records what Koha answers, as the library that supplies, to the ISO 18626 messages of a
# library that asks, and the messages it sends back, for the evolution roadmap item W6-03
# (docs/specs/circulation/interlibrary-loan.md, sections 15 and 16), in
# `crates/elzevir-sources/tests/data/koha-iso18626-oracle.tsv`.
#
# The messages are given to the functions that Koha's own controller calls, in its order
# (`Koha::REST::V1::ILL::ISO18626::message`), with no server and no network: the one place
# that sends (`LWP::UserAgent::post`) is replaced, and what would go is recorded. The
# preferences are given to this process only (`OVERRIDE_SYSPREF_`). A fictional branch,
# category, patron and agency are inserted inside one transaction that is undone at the end,
# and the next ids are put back. The hours are written as `HOUR`, the number of Koha's
# request as `KOHA-ID`. It prints tab-separated lines:
#   sent <case> <what was sent to Koha>
#   answer <case> <status of HTTP> <what Koha answers>
#   told <case> <the message Koha sends back>
# Koha writes the children of an element in no fixed order, so two recordings differ in it.
# Run it on the disposable oracle only, feeding it to `koha-shell <instance>` on its
# standard input.
use Modern::Perl;
use utf8;
use C4::Context;
use HTTP::Response;
use JSON qw( decode_json encode_json );
use JSON::Validator::Schema::OpenAPIv2;
use Koha::Database;
use Koha::ILL::ISO18626;
use Koha::ILL::ISO18626::Request;
use Koha::ILL::ISO18626::Requests;
use Koha::Patron;
use Koha::REST::V1;
use LWP::UserAgent;
use XML::LibXML;

my $code   = 'FICTILLA';
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
binmode STDOUT, ':raw';
$| = 1;
# Koha's own database layer complains of each request kept; the rest is said.
$SIG{__WARN__} = sub { warn @_ unless $_[0] =~ /HASH ref as bind value/ };
my @told;
{
    no warnings qw( redefine once );
    *LWP::UserAgent::request = sub { die "nothing goes out\n" };
    *LWP::UserAgent::post    = sub {
        my ( $self, $address, %how ) = @_;
        push @told, $how{Content};
        return HTTP::Response->new( 200, 'OK', [ 'Content-Type' => 'application/xml' ], '' );
    };
}
$ENV{"OVERRIDE_SYSPREF_$_->[0]"} = $_->[1] for [ ILLModule => 1 ], [ IllLog => 0 ], [ BorrowersLog => 0 ];

say '# Koha ' . C4::Context->preference('Version') . ' on the oracle: tools/koha-parity/interlibrary_iso18626.pl';

my @counted = qw(
    borrowers iso18626_requesting_agencies iso18626_requests iso18626_messages action_logs message_queue
);
my %next = map {
    $_ => $dbh->selectrow_array(
        'SELECT AUTO_INCREMENT FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?', {}, $_
    )
} @counted;

# Koha installed from its packages looks for the description of the messages in a folder that
# the packages do not make (`lib/api`), so these functions stop there: it is given to them
# from the folder where it is.
my $spec = $INC{'Koha/REST/V1.pm'} =~ s{/lib/Koha/REST/V1\.pm$}{/api/v1/swagger/swagger_bundle.json}r;
{
    no warnings qw( redefine once );
    my $new = JSON::Validator::Schema::OpenAPIv2->can('new');
    *JSON::Validator::Schema::OpenAPIv2::new = sub { return $new->( $_[0], $spec ) };
}
my $plain = sub {
    my ($xml) = @_;
    $xml =~ s/^<\?xml[^>]*\?>\s*//;
    $xml =~ s/>\s+</></g;
    $xml =~ s/\s+$//;
    $xml =~ s/\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:?\d\d)?/HOUR/g;
    $xml =~ s{(<supplyingAgencyRequestId>)\d+(<)}{$1KOHA-ID$2}g;
    return $xml;
};

$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Biblioteca Ficticia')}, {}, $code );
    $dbh->do(
        q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)},
        {}, $code
    );
    C4::Context->set_userenv( undef, 'oracle', undef, 'Oracle', 'Oracle', $code, 'Ficticia', 0, '', '', '' );
    my $partner = Koha::Patron->new(
        { categorycode => $code, branchcode => $code, surname => 'Ficticia', cardnumber => $code, dateexpiry => '2099-12-31' }
    )->store;
    $dbh->do(
        q{INSERT INTO iso18626_requesting_agencies (name, borrowernumber, type, account_id, securityCode, callback_endpoint)
          VALUES ('Ficticia', ?, 'ISIL', 'conta-ficticia', 'codigo-ficticio', 'http://127.0.0.1:9/')},
        {}, $partner->borrowernumber
    );

    my $asks_by = sub {
        my ( $code_given, $number, $koha, $account ) = @_;
        $account //= 'conta-ficticia';
        return
              '<supplyingAgencyId><agencyIdType>ISIL</agencyIdType><agencyIdValue>XX-SUP</agencyIdValue></supplyingAgencyId>'
            . '<requestingAgencyId><agencyIdType>ISIL</agencyIdType><agencyIdValue>XX-REQ</agencyIdValue></requestingAgencyId>'
            . '<timestamp>2026-12-27T12:00:00Z</timestamp>'
            . "<requestingAgencyRequestId>$number</requestingAgencyRequestId>"
            . ( $koha ? "<supplyingAgencyRequestId>$koha</supplyingAgencyRequestId>" : '' )
            . "<requestingAgencyAuthentication><accountId>$account</accountId><securityCode>$code_given</securityCode></requestingAgencyAuthentication>";
    };
    my $wrapped = sub {
        return
            '<ISO18626Message xmlns="http://illtransactions.org/2013/iso18626" xmlns:ill="http://illtransactions.org/2013/iso18626" ill:version="2021-3">'
            . $_[0]
            . '</ISO18626Message>';
    };
    my $request = sub {
        my ( $number, $rest, $given, $account ) = @_;
        return '<request><header>' . $asks_by->( $given // 'codigo-ficticio', $number, undef, $account ) . "</header>$rest</request>";
    };
    my $says = sub {
        my ( $number, $koha, $action, $note ) = @_;
        return
              '<requestingAgencyMessage><header>'
            . $asks_by->( 'codigo-ficticio', $number, $koha )
            . "</header><action>$action</action>"
            . ( $note ? "<note>$note</note>" : '' )
            . '</requestingAgencyMessage>';
    };

    # As the controller does with what arrives.
    my $post = sub {
        my ( $case, $xml ) = @_;
        utf8::encode($xml);
        say join "\t", 'sent', $case, $plain->($xml);
        my ( $status, $body ) = eval {
            my $doc    = XML::LibXML->new->parse_string($xml);
            my $json   = Koha::ILL::ISO18626::message_without_envelope( Koha::REST::V1::parse_xml( $doc->documentElement, $spec ) );
            my ($type) = keys %$json;
            return ( 400, "Invalid message type $type" ) unless grep { $_ eq $type } @{ Koha::ILL::ISO18626::message_types() };
            if ( my $errors = Koha::ILL::ISO18626::is_invalid( $type, $json ) ) {
                return ( 400, Koha::ILL::ISO18626::xml_with_envelope( Koha::ILL::ISO18626::error_response( $type . 'Confirmation', $errors ) ) );
            }
            my $agency = Koha::ILL::ISO18626::is_auth_ok( $type, $json );
            return (
                400,
                Koha::ILL::ISO18626::xml_with_envelope(
                    Koha::ILL::ISO18626::error_response(
                        $type . 'Confirmation',
                        { errorValue => 'AuthenticationFailed', errorMessage => 'Invalid accountId or securityCode provided.' }
                    )
                )
            ) unless $agency;
            my $done = Koha::ILL::ISO18626::confirmation_response( $type, encode_json($json), $agency );
            return ( $done->{status}, Koha::ILL::ISO18626::xml_with_envelope( $done->{openapi} ) );
        };
        ( $status, $body ) = ( 500, 'it breaks: ' . ( $@ =~ s/ at .*//sr ) ) if $@;
        utf8::encode($body) if utf8::is_utf8($body);
        say join "\t", 'answer', $case, $status, $plain->($body);
        return Koha::ILL::ISO18626::Requests->search( {}, { order_by => { -desc => 'iso18626_request_id' }, rows => 1 } )->next;
    };

    my $book =
          '<bibliographicInfo><title>Livro fictício</title><author>Autora Fictícia</author><edition>2. ed.</edition>'
        . '<bibliographicItemId><bibliographicItemIdentifierCode>ISBN</bibliographicItemIdentifierCode><bibliographicItemIdentifier>9788500000003</bibliographicItemIdentifier></bibliographicItemId></bibliographicInfo>'
        . '<publicationInfo><publisher>Editora Fictícia</publisher><publicationDate>1999</publicationDate></publicationInfo>'
        . '<serviceInfo><requestType>New</requestType><serviceType>Loan</serviceType><needBeforeDate>2027-01-31T23:59:59Z</needBeforeDate><note>Obrigado</note></serviceInfo>'
        . '<requestingAgencyInfo><name>Biblioteca Fictícia</name></requestingAgencyInfo>';
    my $copy =
          '<bibliographicInfo><title>Revista fictícia</title><titleOfComponent>Artigo fictício</titleOfComponent><authorOfComponent>Autor Fictício</authorOfComponent><volume>12</volume><issue>3</issue><pagesRequested>45-67</pagesRequested>'
        . '<bibliographicItemId><bibliographicItemIdentifierCode>ISSN</bibliographicItemIdentifierCode><bibliographicItemIdentifier>0000-0019</bibliographicItemIdentifier></bibliographicItemId></bibliographicInfo>'
        . '<publicationInfo><publicationDate>2001</publicationDate></publicationInfo>'
        . '<serviceInfo><requestType>New</requestType><serviceType>Copy</serviceType></serviceInfo>';
    my $least = '<bibliographicInfo><title>Só o título</title></bibliographicInfo><serviceInfo><serviceType>Loan</serviceType></serviceInfo>';

    $post->( 'a book, with everything', $wrapped->( $request->( 'E-1', $book ) ) );
    ( my $mail = $book ) =~ s{</name>}{</name><address><electronicAddress><electronicAddressType>Email</electronicAddressType><electronicAddressData>pedidos\@example.org</electronicAddressData></electronicAddress></address>};
    $post->( 'a book, with an address of e-mail', $wrapped->( $request->( 'E-9', $mail ) ) );
    $post->( 'a copy',                  $wrapped->( $request->( 'E-2', $copy ) ) );
    $post->( 'the title alone',         $wrapped->( $request->( 'E-3', $least ) ) );
    $post->( 'the same number again',   $wrapped->( $request->( 'E-3', $least ) ) );
    $post->( 'with no envelope',        $request->( 'E-4', $least ) );
    $post->( 'the wrong code',          $wrapped->( $request->( 'E-5', $least, 'errado' ) ) );
    $post->( 'an account Koha does not know', $wrapped->( $request->( 'E-10', $least, 'codigo-ficticio', 'outra' ) ) );
    $post->( 'with no kind of service', $wrapped->( $request->( 'E-6', '<bibliographicInfo><title>Sem tipo</title></bibliographicInfo><serviceInfo><note>x</note></serviceInfo>' ) ) );
    $post->( 'a kind that is not of the standard', $wrapped->( $request->( 'E-7', '<bibliographicInfo><title>Tipo errado</title></bibliographicInfo><serviceInfo><serviceType>Emprestimo</serviceType></serviceInfo>' ) ) );

    my $asked = $post->( 'asked, for the actions', $wrapped->( $request->( 'E-8', $least ) ) );
    my $id    = $asked->iso18626_request_id;
    $post->( "action $_", $wrapped->( $says->( 'E-8', $id, $_ ) ) )
        for qw( StatusRequest Received Renew HoldReturn ShippedForward Notification Lost ShippedReturn Cancel );
    $post->( 'a request Koha does not know', $wrapped->( $says->( 'E-8', 999999999, 'StatusRequest' ) ) );
    $post->( 'with no number of Koha',       $wrapped->( $says->( 'E-8', undef,     'StatusRequest' ) ) );

    # What Koha sends back when its staff change the status.
    my $tell = sub {
        my ( $case, $number, %how ) = @_;
        my $kept = $post->( "asked, $case", $wrapped->( $request->( $number, $least ) ) );
        $kept->discard_changes;
        @told = ();
        my $first = delete $how{first};
        $kept->progress_request( 'supplyingAgency', { status => $first } ) if $first;
        @told = ();
        $kept->discard_changes;
        $kept->progress_request( 'supplyingAgency', \%how );
        say join "\t", 'told', $case, @told ? $plain->( $told[-1] ) : 'nothing';
        $kept->discard_changes;
        say join "\t", 'told', "$case, and Koha keeps", $kept->status;
        return $kept;
    };
    $tell->( 'ExpectToSupply', 'E-20', status => 'ExpectToSupply', expectedDeliveryDate => '2027-01-15' );
    $tell->( 'WillSupply',     'E-21', status => 'WillSupply', messageInfoNote => 'Vai amanhã' );
    $tell->( 'Loaned',         'E-22', status => 'Loaned' );
    {
        # The message has the loan when the request has one: a loan that is only told, not made.
        no warnings qw( redefine once );
        local *Koha::ILL::ISO18626::Request::get_checkout = sub { return bless {}, 'Fictional::Loan' };
        *Fictional::Loan::date_due  = sub { return '2027-02-10 23:59:00' };
        *Fictional::Loan::issuedate = sub { return '2027-01-11 10:00:00' };
        *Fictional::Loan::item      = sub { return $_[0] };
        *Fictional::Loan::barcode   = sub { return 'FICTICIO-1' };
        $tell->( 'Loaned, with its loan', 'E-33', status => 'Loaned' );
    }
    $tell->( 'Unfilled',       'E-23', status => 'Unfilled', reasonUnfilled => 'NotHeld' );
    $tell->( 'RetryPossible',  'E-24', status => 'RetryPossible', reasonRetry => 'OnLoan', retryAfter => '2027-02-01' );
    $tell->( 'RetryPossible with no day', 'E-32', status => 'RetryPossible', reasonRetry => 'OnLoan' );
    $tell->( 'cancelled, yes', 'E-25', status => 'Cancelled', answerYesNo => 'Y' );
    $tell->( 'cancelled, no',  'E-26', first => 'WillSupply', status => 'Cancelled', answerYesNo => 'N' );
    $tell->( 'LoanCompleted',  'E-27', first => 'Loaned', status => 'LoanCompleted' );
    $tell->( 'CopyCompleted',  'E-28', status => 'CopyCompleted' );
    $tell->( 'Overdue',        'E-29', first => 'Loaned', status => 'Overdue' );
    $tell->( 'Recalled',       'E-30', first => 'Loaned', status => 'Recalled' );
    my $over = $tell->( 'CompletedWithoutReturn', 'E-31', first => 'Loaned', status => 'CompletedWithoutReturn' );
    $post->( 'an action once it ended', $wrapped->( $says->( 'E-31', $over->iso18626_request_id, 'StatusRequest' ) ) );
    1;
} or warn $@;
$schema->storage->txn_rollback;
$dbh->do("ALTER TABLE $_ AUTO_INCREMENT = $next{$_}") for grep { $next{$_} } keys %next;
