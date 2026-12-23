// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everyday English words, M to Z, in alphabetical order.

pub(super) const WORDS: &str = "\
machine machines mad made magazine magic mail main mainly maintain maintenance major majority \
make maker makes making male mall man manage managed management manager managers managing \
manner manual manufacturing many map maps march margin mark marked market marketing markets \
marks marriage married mass massive master match matches mate material materials math matter \
matters maximum may maybe me meal meals mean meaning means meant meanwhile measure measures \
meat mechanism media medical medicine medium meet meeting meetings meets member members \
membership memory men mental mention mentioned menu merge mess message messages met metal \
method methods metric metrics mic middle midnight might mile miles military milk million \
millions mind minds mine minimum minor minute minutes mirror miss missed missing mission \
mistake mistakes mix mixed mobile mode model models modern modify mom moment moments monday \
money monitor month monthly months mood moon more moreover morning most mostly mother motion \
motivation motor mountain mountains mouse mouth move moved movement moves movie movies moving \
much multiple muscle museum music must my myself mystery nail name named names narrow nasty \
nation national natural naturally nature near nearby nearly necessarily necessary neck need \
needed needs negative negotiate neighbor neighborhood neighbors neither nerve nervous net \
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
