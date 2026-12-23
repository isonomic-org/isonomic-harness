// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The everyday English words the vocabulary never replaces.

use std::collections::HashSet;
use std::sync::OnceLock;

/// Is `word` (lower case, straight apostrophe) an everyday English word?
pub(super) fn is_common(word: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| COMMON.split_whitespace().collect())
        .contains(word)
}

/// The most common English words with their usual forms, in alphabetical
/// order, separated by spaces.
pub const COMMON: &str = "\
a able about above accept access accident according account across act action active activity \
actual actually add added adding addition additional address admit adult advance advice affair \
affect afford afraid after afternoon again against age agency agent agents ago agree agreed \
agreement ahead aim air airport album alive all allow allowed allows almost alone along \
already alright also alternative although always am amazing among amount amounts an analysis \
ancient and anger angle angry animal animals announce annual another answer answered answers \
anxiety any anybody anymore anyone anything anyway anywhere apart apartment apologize app \
apparent apparently appeal appear appears apple application applications applied apply \
appointment appreciate approach appropriate approval approve approved apps april are area \
areas aren't argue argument arm arms army around arrange arrangement arrive arrived art \
article articles artist artists as ask asked asking asks asleep aspect assess asset assets \
assign assist assistant associate association assume at ate attach attached attack attempt \
attend attention attitude attorney attract audience audio august aunt author authority auto \
available average avoid award aware away awesome awful baby back background bad badly bag bags \
bake balance ball band bank banks bar bare barely bars base baseball based basic basically \
basis basket basketball bat bath bathroom battery battle be beach bear beat beautiful beauty \
became because become becomes becoming bed bedroom beds beef been beer before began begin \
beginning begins behavior behind being belief believe believed bell belong below belt bench \
benefit benefits beside besides best bet better between beyond bicycle big bigger biggest bike \
bill billion bills bird birds birth birthday bit bite bits black blame blank blind block \
blocks blog blood blow blue board boards boat boats body bomb bond bone bones book booked \
booking books boot boots border bored boring born borrow boss both bother bottle bottom bought \
bowl box boxes boy boyfriend boys brain branch brand brave bread break breakfast breaking \
breaks breath breathe bridge brief bright brilliant bring bringing brings broad broke broken \
brother brothers brought brown brush budget bug bugs build building buildings builds built \
bunch burn burned bus business businesses busy but button buttons buy buying by bye cabinet \
cable cake calendar call called calling calls calm came camera camp campaign campus can can't \
cancel cancer candidate candidates cannot cap capable capacity capital captain capture car \
card cards care career careful carefully cares carry carrying cars case cases cash cast cat \
catch category cats caught cause caused causes cell cells center central century certain \
certainly chain chair chairman chairs challenge challenges champion chance chances change \
changed changes changing channel channels chapter character characters charge charged charges \
chart charts chat cheap cheaper cheapest check checked checking checks cheese chef chemical \
chest chicken chief child childhood children chocolate choice choices choose chose chosen \
church circle circumstances cities citizen citizens city civil claim claims class classes \
classic clean cleaned cleaning clear clearly click client clients climate climb clock close \
closed closely closer closing cloth clothes clothing cloud clouds club clubs clue coach coast \
coat code codes coffee cold collar collect collection college color colors column columns \
combination combine come comes comfort comfortable coming command comment comments commercial \
commission commit commitment committee common communicate communication communities community \
companies company compare compared comparison compete competition complain complaint complete \
completed completely complex complicated component computer computers concept concern \
concerned concerns concert conclusion condition conditions conference confidence confident \
confirm confirmed conflict confused congratulations connect connected connection consider \
considered consistent constant constantly construction consumer contact contacts contain \
contains content contents context continue continued continues contract contracts contrast \
contribute control controls conversation convert convince cook cookies cooking cool copies \
copy core corner correct correctly cost costs cotton cough could couldn't council count \
counter countries country counts county couple courage course courses court cousin cover \
covered covers cow crack craft crash crazy cream create created creates creating creation \
creative credit crew crime crisis critical cross crowd cruel cry culture cup cups curious \
current currently curve custom customer customers cut cuts cutting cycle dad daily damage \
dance dancing danger dangerous dare dark data database date dates daughter day days dead \
deadline deal dealing deals dear death debate debt decade december decide decided decision \
decisions deep deeply deer default defense define definitely definition degree degrees delay \
delete deliver delivered delivery demand demo democracy department depend depending depends \
depth describe described description desert deserve design designed designer designs desire \
desk despite destroy detail detailed details determine develop developed developer developers \
developing development device devices devil dialog did didn't die died diet difference \
differences different difficult difficulty dig digital dinner direct direction directions \
directly director dirt dirty disagree disappear disappointed disaster discount discover \
discovered discovery discuss discussed discussion disease dish dishes disk display distance \
distribution district divide divided division divorce do doctor doctors document documents \
does doesn't dog dogs doing dollar dollars domain don't done door doors dot double doubt down \
download downtown dozen draft drag drama draw drawing drawn dream dreams dress drink drinking \
drinks drive driven driver drivers drives driving drop dropped drops drove drug drugs dry duck \
due dumb during dust duty each ear earlier early earn ears earth ease easier easily east \
eastern easy eat eating economic economy edge edit editing editor education effect effective \
effects efficient effort efforts egg eggs eight eighteen eighth eighty either election \
electric electronic element elements eleven else elsewhere email emails emergency emotion \
emotional employee employees employer empty enable encourage end ended ending ends enemy \
energy engage engine engineer engineering engineers enjoy enjoyed enormous enough ensure enter \
entered enterprise entertainment entire entirely entry environment equal equipment error \
errors escape especially essential essentially establish estate estimate etc evaluate even \
evening event events eventually ever every everybody everyday everyone everything everywhere \
evidence exact exactly exam examine example examples excellent except exchange excited \
exciting excuse exercise exist existing exists exit expand expect expected expensive \
experience experiences experiment expert experts explain explained explains explanation export \
express expression extend extended extension extra extreme extremely eye eyes face faces \
facility fact factor factors factory facts fail failed fails failure fair fairly faith fall \
fallen falling falls false familiar families family famous fan fancy fans far farm farmer \
farmers fast faster fat father fault favor favorite fear feature features february fed fee \
feed feedback feel feeling feelings feels fees feet fell fellow felt female fence few fewer \
field fields fifteen fifth fifty fight fighting figure figured figures file files fill filled \
film films filter final finally finance financial find finding finds fine finger fingers \
finish finished fire fired firm first fish fishing fit fits five fix fixed fixes fixing flag \
flash flat flew flight flights float floor flow flower flowers fly flying focus focused folder \
folders folks follow followed following follows food foods fool foot football for force forced \
forces foreign forest forever forget forgot forgotten form formal format former forms forth \
fortune forty forward found foundation four fourteen fourth frame free freedom freeze french \
frequency frequently fresh friday friend friendly friends from front fruit frustrated full \
fully fun function functions fund funding funds funny furniture further future gain game games \
gap garage garden gas gate gather gave gear general generally generate generation generous \
gentle gentleman get gets getting giant gift gifts girl girlfriend girls give given gives \
giving glad glass glasses global go goal goals goes going gold golden golf gone gonna good \
goodbye goods got gotta gotten government grab grade grand grandfather grandmother grant grass \
gray great greater greatest greatly green grew grey grocery ground group groups grow growing \
grown growth guarantee guard guess guest guests guide guilty guitar gun guns guy guys habit \
habits had hadn't hair half hall hand handed handle hands hang happen happened happening \
happens happy hard harder hardly hardware harm has hasn't hat hate have haven't having he he'd \
he'll he's head headache headed heading heads health healthy hear heard hearing heart heat \
heavy height held hell hello help helped helpful helping helps hence her here here's hero hers \
herself hey hi hidden hide high higher highest highlight highly highway hill him himself hire \
hired hiring his historical history hit hits hold holding holds hole holiday holidays home \
homes honest honestly honey honor hope hoped hopefully hopes hoping horrible horse hospital \
host hot hotel hotels hour hours house household houses housing how how's however huge human \
humans humor hundred hundreds hung hungry hunt hurry hurt husband i i'd i'll i'm i've ice icon \
idea ideal ideas identify identity if ignore ill illegal illness image images imagine \
immediate immediately impact implement implementation import importance important impossible \
impress impressed impression impressive improve improved improvement improvements in inch \
inches incident include included includes including income increase increased increases \
increasing incredible incredibly indeed independent index indicate individual individuals \
industrial industry influence inform information initial initially initiative injury inner \
innocent input inside insist install installed instance instead institution instruction \
instructions insurance intelligence intelligent intend intended intention interact interaction \
interest interested interesting interface internal international internet interview interviews \
into introduce introduced introduction invest investigate investment investors invitation \
invite invited invoice invoices involve involved iron is island isn't isolated issue issues it \
it'll it's item items its itself jacket jail january job jobs join joined joint joke jokes \
journal journey joy judge juice july jump june junior jury just justice justify keen keep \
keeping keeps kept key keyboard keys kick kid kids kill killed kind kinda kindly kinds king \
kiss kitchen knee knew knife knock know knowing knowledge known knows lab label labels labor \
lack ladder ladies lady lake lamp land landed landing lane language languages laptop large \
largely larger largest last lasted late lately later latest latter laugh laughing launch \
launched law lawn laws lawyer lay layer layers layout lazy lead leader leaders leadership \
leading leads leaf league lean learn learned learning least leather leave leaves leaving \
lecture led left leg legal legs lemon length less lesson lessons let let's lets letter letters \
letting level levels library license lie lies life lift light lights like liked likely likes \
limit limited limits line lines link linked links lion lip lips list listed listen listening \
lists literally little live lived lives living load loaded loading loan local location \
locations lock locked log logic login logo logs lonely long longer look looked looking looks \
loose lord lose losing loss lost lot lots loud love loved lovely loves low lower luck lucky \
lunch lying machine machines mad made magazine magic mail main mainly maintain maintenance \
major majority make maker makes making male mall man manage managed management manager \
managers managing manner manual manufacturing many map maps march margin mark marked market \
marketing markets marks marriage married mass massive master match matches mate material \
materials math matter matters maximum may maybe me meal meals mean meaning means meant \
meanwhile measure measures meat mechanism media medical medicine medium meet meeting meetings \
meets member members membership memory men mental mention mentioned menu merge mess message \
messages met metal method methods metric metrics mic middle midnight might mile miles military \
milk million millions mind minds mine minimum minor minute minutes mirror miss missed missing \
mission mistake mistakes mix mixed mobile mode model models modern modify mom moment moments \
monday money monitor month monthly months mood moon more moreover morning most mostly mother \
motion motivation motor mountain mountains mouse mouth move moved movement moves movie movies \
moving much multiple muscle museum music must my myself mystery nail name named names narrow \
nasty nation national natural naturally nature near nearby nearly necessarily necessary neck \
need needed needs negative negotiate neighbor neighborhood neighbors neither nerve nervous net \
network networks never nevertheless new newer newest news newspaper next nice night nights \
nine nineteen ninety ninth no nobody node noise none noon nor normal normally north northern \
nose not note notebook noted notes nothing notice noticed notification novel november now \
nowhere number numbers numerous nurse nuts object objective objects obligation observe obtain \
obvious obviously occasion occasionally occur occurred ocean october odd of off offer offered \
offering offers office officer officers offices official often oh oil ok okay old older oldest \
on once one ones online only onto open opened opening opens operate operating operation \
operations operator opinion opinions opportunities opportunity opposite option options or \
orange order ordered orders ordinary organization organize organized original originally other \
others otherwise ought our ours ourselves out outcome outdoor output outside over overall \
overnight overview owe own owned owner owners owns pace pack package packages packed page \
pages paid pain painful paint painted painting pair pan panel panic pants paper papers \
paragraph parent parents park parking parks part participate particular particularly parties \
partly partner partners partnership parts party pass passed passes passing passion password \
past paste patch path patience patient patients pattern patterns pause pay paying payment \
payments pays peace peak pen pencil pending people per percent percentage perfect perfectly \
perform performance perhaps period permanent permission permissions permit person personal \
personality personally persons perspective pet phase phone phones photo photos phrase physical \
piano pick picked picking picks picture pictures pie piece pieces pile pilot pin pink pipe \
pitch pizza place placed places plain plan plane planet planned planning plans plant plants \
plastic plate platform platforms play played player players playing plays please pleased \
pleasure plenty plug plus pocket poem poet poetry point pointed points police policies policy \
polite political politics poll pool poor pop popular population port position positions \
positive possess possibility possible possibly post posted posts pot potato potatoes potential \
potentially pound pounds power powerful practical practice pray prefer preference preferred \
pregnant preparation prepare prepared presence present presentation presented presents \
preserve president press pressed pressure pretend pretty prevent preview previous previously \
price prices pricing pride primarily primary prime principle print printed printer prior \
priorities priority prison privacy private prize probably problem problems procedure proceed \
process processes processing produce produced producer product production products \
professional professor profile profit profits program programs progress project projects \
promise promised promote promotion prompt proof proper properly property proposal propose \
proposed protect protected protection proud prove proved provide provided provider provides \
providing public publish published pull pulled pump purchase pure purple purpose purposes \
pursue push pushed put puts putting qualified quality quarter quarterly queen queries query \
question questions queue quick quickly quiet quietly quit quite quote quotes race rain raise \
raised ran random range rank ranking rapid rapidly rare rarely rate rates rather rating raw \
reach reached reaches react reaction read reader readers reading reads ready real realistic \
reality realize realized really reason reasonable reasons recall receipt receive received \
recent recently recipe recognize recommend recommendation recommended record recorded \
recording records recover recovery red reduce reduced reduction refer reference references \
reflect refund refuse regard regarding regardless region register registered regret regular \
regularly regulation reject related relation relations relationship relationships relative \
relatively relax release released relevant reliable relief religion religious rely remain \
remaining remains remarkable remember remind reminder reminds remote remove removed rent \
repair repeat repeated replace replaced replacement reply report reported reporter reports \
repository represent representative represents request requested requests require required \
requirement requirements requires research reservation reset resident resolution resolve \
resolved resource resources respect respond response responses responsibility responsible rest \
restaurant restaurants restore result results resume retail retire retirement return returned \
returning returns reveal revenue review reviewed reviews revision revolution reward rice rich \
rid ride riding right rights ring rings rise rising risk risks river road roads rock rocks \
role roles roll rolled rolling roof room rooms root rope rough roughly round route routine row \
rows royal rule rules run running runs rush sad safe safely safety said sail salad salary sale \
sales salt same sample sand sandwich sat satisfied saturday sauce save saved saves saving \
savings saw say saying says scale scared scene schedule scheduled scheme school schools \
science scientific scientist scientists scope score scores scratch scream screen screens \
screenshot script scroll sea search searching season seat seats second secondary seconds \
secret secretary section sections sector secure security see seeing seek seem seemed seems \
seen sees select selected selection self sell selling send sending sends senior sense \
sensitive sent sentence sentences separate september sequence series serious seriously serve \
served server servers serves service services serving session sessions set sets setting \
settings settle setup seven seventeen seventh seventy several severe sex shade shadow shake \
shall shape share shared shares sharing sharp she she'd she'll she's shed sheet shelf shell \
shift shine ship shipped shipping ships shirt shirts shock shoe shoes shoot shooting shop \
shopping shops short shortcut shorter shortly shot shots should shoulder shoulders shouldn't \
shout show showed shower showing shown shows shut sick side sides sight sign signal signals \
signature signed significant significantly signs silence silent silly silver similar simple \
simply since sing singer singing single sink sir sister sisters sit site sites sits sitting \
situation situations six sixteen sixth sixty size sizes skill skills skin skip sky sleep \
sleeping slide slides slight slightly slip slow slowly small smaller smart smell smile smoke \
smooth snow so social society soft software soil sold soldier soldiers solid solution \
solutions solve solved some somebody somehow someone something sometime sometimes somewhat \
somewhere son song songs soon sorry sort sorts soul sound sounded sounds soup source sources \
south southern space spaces speak speaker speakers speaking special specific specifically \
speech speed spell spelling spend spending spent spirit spoke spoken sport sports spot spots \
spread spring square stable staff stage stairs stand standard standards standing stands star \
stars start started starting starts startup state stated statement statements states station \
status stay stayed staying stays steal steel step steps stick still stock stocks stole stomach \
stone stood stop stopped stopping stops storage store stores stories storm story straight \
strange stranger strategies strategy stream street streets strength stress stretch strict \
strike string strip strong stronger strongly struck structure struggle stuck student students \
studied studies studio study studying stuff stupid style subject subjects submit submitted \
subscription succeed success successful successfully such sudden suddenly suffer sugar suggest \
suggested suggestion suggestions suggests suit suitable suite sum summary summer sun sunday \
super supply support supported supports suppose supposed sure surely surface surgery surprise \
surprised surprising surround survey survive suspect sweet swim switch symbol sync system \
systems tab table tables tabs tag tags tail take taken takes taking tale talent talk talked \
talking talks tall tank tap tape target targets task tasks taste taught tax taxes tea teach \
teacher teachers teaching team teams tear tears technical technique techniques technology \
teeth telephone television tell telling tells temperature template temporary ten tend tent \
tenth term terms terrible test tested testing tests text texts than thank thanks that that'll \
that's the theater their them theme themselves then theory therapy there there's therefore \
these they they'd they'll they're they've thick thin thing things think thinking thinks third \
thirteen thirty this those though thought thoughts thousand thousands thread threat three \
threw throat through throughout throw throwing thrown thumb thursday thus ticket tickets tie \
tied tight till time timeline times timing tiny tip tips tire tired title titles to today toe \
together toilet told tomorrow tone tongue tonight tons too took tool tools tooth top topic \
topics total totally touch tough tour tourist toward towards tower town toy toys track \
tracking tracks trade tradition traditional traffic train trained training trains transfer \
transition translate translation transport trash travel traveling treat treated treatment tree \
trees trend trends trial tried tries trigger trip trips trouble truck trucks true truly trust \
truth try trying tube tuesday tune turn turned turning turns twelve twenty twice two type \
types typical typically typing ugly ultimate ultimately unable uncle under understand \
understanding understood unfortunately unhappy union unique unit units universe university \
unknown unless unlike unlikely until unusual up update updated updates upgrade upload upon \
upper upset urban urgent us usage use used useful user users uses using usual usually utility \
vacation valid valley valuable value values variable variety various vast vegetable vegetables \
vehicle vehicles vendor verify version versions very via victim victory video videos view \
viewed views village violence virtual visible vision visit visited visiting visitor visitors \
visual voice voices volume volunteer vote voted wage wages wait waited waiting wake walk \
walked walking walks wall walls want wanted wants war warm warn warning was wash wasn't waste \
watch watched watching water wave waves way ways we we'd we'll we're we've weak wealth weapon \
wear wearing weather web website websites wedding wednesday week weekend weekly weeks weigh \
weight weird welcome well went were weren't west western wet what what's whatever wheel wheels \
when whenever where where's whereas wherever whether which while whispered white who who's \
whoever whole whom whose why wide widely wife wild will willing win wind window windows wine \
wing wings winner winning wins winter wire wise wish wishes with within without witness woke \
woman women won won't wonder wonderful wondering wood wooden word words wore work worked \
worker workers workflow working works workshop world worried worry worse worst worth would \
wouldn't wow wrap write writer writers writes writing written wrong wrote yard yeah year years \
yellow yes yesterday yet you you'd you'll you're you've young younger your yours yourself \
youth zero zone";
