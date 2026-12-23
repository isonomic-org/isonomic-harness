// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everyday English words, A to L, in alphabetical order.

pub(super) const WORDS: &str = "\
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
lunch lying";
