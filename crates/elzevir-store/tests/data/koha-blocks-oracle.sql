-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional home page blocks recorded from the Koha oracle for docs/specs/interface/appearance.md,
-- section 4: the blocks Koha::AdditionalContents::search_for_display gives for each HTML customization
-- location on the day below, for an anonymous reader and for one of MAIN, with the rows dumped as SQL.
-- Recorded on the oracle (Koha 26.0505000) on 2026-12-06, inside a transaction undone at the end.
-- day: 2026-12-06
-- OpacMainUserBlock: b,o,a
-- OpacMainUserBlock MAIN: b,o,c,a
-- OpacNav: f
-- OpacNav MAIN: f
-- OpacNavBottom:
-- OpacNavBottom MAIN:
-- OpacNavRight: e
-- OpacNavRight MAIN: e
-- opaccredits: h
-- opaccredits MAIN: h,i
-- OpacLoginInstructions: j
-- OpacLoginInstructions MAIN: j
-- IntranetmainUserblock: k
-- IntranetmainUserblock MAIN: k,l
-- StaffLoginInstructions: m
-- StaffLoginInstructions MAIN: m
-- opacheader: n
-- opacheader MAIN: n
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('MAIN','Sede');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'F0001','Fictícia','MAIN','ADU');
CREATE TABLE `additional_contents` (`id` text, `category` text, `code` text, `location` text, `branchcode` text, `published_on` text, `updated_on` text, `expirationdate` text, `number` text, `borrowernumber` text);
INSERT INTO `additional_contents` VALUES ('207','html_customizations','elzevir-proof-block-a','OpacMainUserBlock',NULL,'2026-11-26','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('208','html_customizations','elzevir-proof-block-b','OpacMainUserBlock',NULL,'2026-12-01','2026-12-06 07:47:09',NULL,'2',NULL);
INSERT INTO `additional_contents` VALUES ('209','html_customizations','elzevir-proof-block-c','OpacMainUserBlock','MAIN','2026-12-03','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('210','html_customizations','elzevir-proof-block-d','OpacMainUserBlock',NULL,'2026-12-07','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('211','html_customizations','elzevir-proof-block-e','OpacNavRight',NULL,'2026-12-04','2026-12-06 07:47:09',NULL,'1',NULL);
INSERT INTO `additional_contents` VALUES ('212','html_customizations','elzevir-proof-block-f','OpacNav',NULL,'2026-12-05','2026-12-06 07:47:09','2026-12-06',NULL,NULL);
INSERT INTO `additional_contents` VALUES ('213','html_customizations','elzevir-proof-block-g','OpacNavBottom',NULL,'2026-12-02','2026-12-06 07:47:09','2026-12-05',NULL,NULL);
INSERT INTO `additional_contents` VALUES ('214','html_customizations','elzevir-proof-block-h','opaccredits',NULL,'2026-11-30','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('215','html_customizations','elzevir-proof-block-i','opaccredits','MAIN','2026-11-30','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('216','html_customizations','elzevir-proof-block-j','OpacLoginInstructions',NULL,'2026-12-05','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('217','html_customizations','elzevir-proof-block-k','IntranetmainUserblock',NULL,'2026-11-29','2026-12-06 07:47:09',NULL,'1',NULL);
INSERT INTO `additional_contents` VALUES ('218','html_customizations','elzevir-proof-block-l','IntranetmainUserblock','MAIN','2026-12-04','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('219','html_customizations','elzevir-proof-block-m','StaffLoginInstructions',NULL,'2026-12-03','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('220','html_customizations','elzevir-proof-block-n','opacheader',NULL,'2026-12-05','2026-12-06 07:47:09',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('221','html_customizations','elzevir-proof-block-o','OpacMainUserBlock',NULL,'2026-12-01','2026-12-06 07:47:09',NULL,'2',NULL);
CREATE TABLE `additional_contents_localizations` (`id` text, `additional_content_id` text, `title` text, `content` text, `lang` text, `updated_on` text);
INSERT INTO `additional_contents_localizations` VALUES ('323','207','Boas-vindas','<p>Bem-vindo à <strong>Biblioteca Fictícia</strong>.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('324','208','Horário','<p>Aberta de segunda a sexta.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('325','209','Sede','<p>Aviso só da sede.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('326','210','Amanhã','<p>Ainda não.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('327','211','Atalhos','<ul><li>Catálogo</li></ul>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('328','212','Último dia','<p>Hoje ainda aparece.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('329','213','Vencido','<p>Ontem venceu.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('330','214','','<p>Rua Fictícia, 100.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('331','215','','<p>Telefone da sede.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('332','216','','<p>Use o número do cartão.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('333','217','Equipe','<p>Reunião na sexta.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('334','218','Sede','<p>Plantão da sede.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('335','219','','<p>Entre com o login da rede.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('336','220','','<p>Topo próprio.</p>','default','2026-12-06 07:47:09');
INSERT INTO `additional_contents_localizations` VALUES ('337','221','Empate','<p>Mesmo número e dia de b.</p>','default','2026-12-06 07:47:09');
